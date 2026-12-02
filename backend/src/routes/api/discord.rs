use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shared::{
    GetState, Payload, State,
    models::user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator, User},
    response::{ApiResponse, ApiResponseResult},
};
use std::{sync::LazyLock, time::Duration};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

const DISCORD: &str = "https://discord.com/api/v10";
const EVENTS: [(&str, &str); 3] = [
    ("server_purchase", "A paid server was provisioned"),
    ("server_delete", "A server was deleted"),
    ("ticket_create", "A support ticket was opened"),
];

struct Bot {
    token: String,
    key: VerifyingKey,
    application: String,
}

static BOT: LazyLock<Option<Bot>> = LazyLock::new(|| {
    let value = std::env::var("OUTBACK_DISCORD_PUBLIC_KEY").ok()?;
    let key = VerifyingKey::from_bytes(&hex::decode(value.trim()).ok()?.try_into().ok()?).ok()?;
    let token = std::env::var("OUTBACK_DISCORD_BOT_TOKEN")
        .ok()?
        .trim()
        .to_owned();
    let application = std::env::var("OUTBACK_DISCORD_APPLICATION_ID").ok()?;
    (snowflake(&application) && !token.is_empty()).then_some(Bot {
        token,
        key,
        application,
    })
});
static HTTP: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("valid Discord client")
});
static REGISTERED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
static ADOPTED_LEGACY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

fn snowflake(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|number| number != 0)
}

fn invalid(text: &str) -> ApiResponse {
    ApiResponse::error(text).with_status(StatusCode::BAD_REQUEST)
}

fn ephemeral(content: &str) -> Value {
    json!({"type":4,"data":{"content":content,"flags":64,"allowed_mentions":{"parse":[]}}})
}

fn valid_signature(bot: &Bot, headers: &HeaderMap, raw: &[u8]) -> bool {
    let Some(timestamp) = headers
        .get("x-signature-timestamp")
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Ok(seconds) = timestamp.parse::<i64>() else {
        return false;
    };
    if chrono::Utc::now().timestamp().abs_diff(seconds) > 300 {
        return false;
    }
    let Some(signature) = headers
        .get("x-signature-ed25519")
        .and_then(|v| hex::decode(v.as_bytes()).ok())
        .and_then(|value| <[u8; 64]>::try_from(value).ok())
    else {
        return false;
    };
    let message = [timestamp.as_bytes(), raw].concat();
    bot.key
        .verify_strict(&message, &Signature::from_bytes(&signature))
        .is_ok()
}

fn command_options() -> Value {
    let server = json!({"type":3,"name":"server","description":"Server ID from /outback servers","required":true});
    let mut options = vec![
        json!({"type":1,"name":"link","description":"Get a one-time code to link your panel API key"}),
        json!({"type":1,"name":"unlink","description":"Disconnect your panel API key"}),
        json!({"type":1,"name":"servers","description":"List your panel servers"}),
    ];
    for (name, description) in [
        ("start", "Start a server"),
        ("stop", "Stop a server"),
        ("restart", "Restart a server"),
        ("console", "Read recent console output"),
        ("command", "Send a game console command"),
    ] {
        let mut fields = vec![server.clone()];
        if name == "command" {
            fields.push(json!({"type":3,"name":"text","description":"Game command to run","required":true,"max_length":1024}));
        }
        options.push(json!({"type":1,"name":name,"description":description,"options":fields}));
    }
    json!({"name":"outback","description":"Manage your OutbackServer Hosting servers","options":options,
        "integration_types":[0],"contexts":[0]})
}

pub(super) fn configured() -> bool {
    BOT.is_some()
}

pub(crate) fn dedicated_worker() -> bool {
    std::env::var("OUTBACK_DISCORD_DEDICATED_WORKER").as_deref() == Ok("true")
}

pub(super) async fn worker_version(state: &State) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT version FROM discord_worker_state WHERE id=1")
        .fetch_optional(state.database.write())
        .await
}

pub(super) async fn worker_status(state: &State) -> Result<&'static str, sqlx::Error> {
    if !configured() {
        return Ok("unconfigured");
    }
    if !dedicated_worker() {
        return Ok(status().await);
    }
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM discord_worker_state WHERE id=1 AND checked_at>now()-interval '75 seconds'")
        .fetch_optional(state.database.write()).await?;
    Ok(if status.as_deref() == Some("online") {
        "online"
    } else {
        "offline"
    })
}

pub(crate) async fn run_worker(state: State) -> anyhow::Result<()> {
    let monitor = async {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let status = status().await;
            if let Err(error) = sqlx::query("INSERT INTO discord_worker_state (id,version,status,checked_at) VALUES (1,$1,$2,now())
                         ON CONFLICT(id) DO UPDATE SET version=$1,status=$2,checked_at=now()")
                .bind(state.version.to_string()).bind(status).execute(state.database.write()).await {
                tracing::warn!(%error, "could not record Discord worker health");
            } else {
                tokio::fs::write("/tmp/outback-discord-ready", b"ready\n").await?;
            }
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };
    let notifications = async {
        let mut interval = tokio::time::interval(Duration::from_secs(20));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            if let Err(error) = notify(&state).await {
                tracing::warn!(%error, "could not process Discord notifications");
            }
        }
    };
    tokio::select! { result = monitor => result, _ = notifications => Ok(()) }
}

async fn register(bot: &Bot) -> anyhow::Result<()> {
    HTTP.post(format!(
        "{DISCORD}/applications/{}/commands",
        bot.application
    ))
    .header("Authorization", format!("Bot {}", bot.token))
    .json(&command_options())
    .send()
    .await?
    .error_for_status()?;
    Ok(())
}

pub(super) async fn status() -> &'static str {
    let Some(bot) = BOT.as_ref() else {
        return "unconfigured";
    };
    if REGISTERED.get_or_try_init(|| register(bot)).await.is_err() {
        return "offline";
    }
    match HTTP
        .get(format!("{DISCORD}/users/@me"))
        .header("Authorization", format!("Bot {}", bot.token))
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => "online",
        _ => "offline",
    }
}

#[derive(Deserialize)]
struct OptionValue {
    name: String,
    #[serde(default)]
    options: Vec<OptionValue>,
    value: Option<String>,
}

impl OptionValue {
    fn value(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|option| option.name == name)?
            .value
            .as_deref()
    }
}

#[derive(Deserialize)]
struct Interaction {
    id: String,
    application_id: String,
    guild_id: Option<String>,
    token: String,
    member: Option<Member>,
    data: Option<CommandData>,
}

#[derive(Deserialize)]
struct Member {
    user: DiscordUser,
}
#[derive(Deserialize)]
struct DiscordUser {
    id: String,
}
#[derive(Deserialize)]
struct CommandData {
    name: String,
    options: Vec<OptionValue>,
}

async fn interactions(state: GetState, headers: HeaderMap, raw: Bytes) -> ApiResponseResult {
    let bot = BOT.as_ref().ok_or_else(|| {
        ApiResponse::error("Discord is unavailable.").with_status(StatusCode::NOT_FOUND)
    })?;
    if !valid_signature(bot, &headers, &raw) {
        return Err(
            ApiResponse::error("Invalid Discord signature.").with_status(StatusCode::UNAUTHORIZED)
        );
    }
    let value: Value = serde_json::from_slice(&raw).map_err(|_| invalid("Invalid interaction."))?;
    match value["type"].as_u64() {
        Some(1) => return ApiResponse::new_serialized(json!({"type":1})).ok(),
        Some(2) => {}
        _ => return Err(invalid("Unsupported interaction.")),
    }
    let interaction: Interaction =
        serde_json::from_value(value).map_err(|_| invalid("Invalid command."))?;
    if interaction.application_id != bot.application
        || !interaction.guild_id.as_deref().is_some_and(snowflake)
    {
        return ApiResponse::new_serialized(ephemeral(
            "Use this command in a Discord server where the OutbackServer bot is installed.",
        ))
        .ok();
    }
    if dedicated_worker() && !sqlx::query_scalar::<_,bool>("SELECT EXISTS (SELECT 1 FROM discord_worker_state WHERE id=1 AND checked_at>now()-interval '75 seconds')")
        .fetch_one(state.database.write()).await? {
        return ApiResponse::new_serialized(ephemeral("The Discord service is offline. Try again shortly.")).ok();
    }
    let member = interaction
        .member
        .ok_or_else(|| invalid("Missing Discord member."))?;
    if !snowflake(&interaction.id)
        || !snowflake(&member.user.id)
        || interaction.token.is_empty()
        || !interaction
            .token
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"._-".contains(&ch))
    {
        return Err(invalid("Invalid interaction identity."));
    }
    let data = interaction
        .data
        .ok_or_else(|| invalid("Missing command."))?;
    if data.name != "outback" || data.options.len() != 1 {
        return Err(invalid("Unsupported command."));
    }
    if state
        .cache
        .ratelimit("discord-interaction", 1, 300, &interaction.id)
        .await
        .is_err()
    {
        return ApiResponse::new_serialized(ephemeral("This command was already received.")).ok();
    }
    if state
        .cache
        .ratelimit("discord-user", 12, 60, &member.user.id)
        .await
        .is_err()
    {
        return ApiResponse::new_serialized(ephemeral("Too many commands. Try again in a minute."))
            .ok();
    }
    let command = data.options.into_iter().next().expect("one subcommand");
    tokio::spawn(async move {
        let message = execute(&state, &member.user.id, command)
            .await
            .unwrap_or_else(|_| {
                "The panel could not complete the request. Try again shortly.".to_owned()
            });
        let response = HTTP
            .patch(format!(
                "{DISCORD}/webhooks/{}/{}/messages/@original",
                bot.application, interaction.token
            ))
            .json(&json!({"content":message,"allowed_mentions":{"parse":[]}}))
            .send()
            .await;
        if !matches!(response, Ok(response) if response.status().is_success()) {
            tracing::warn!("could not deliver Discord interaction response");
        }
    });
    ApiResponse::new_serialized(json!({"type":5,"data":{"flags":64}})).ok()
}

fn api_path(state: &State, path: &str) -> String {
    format!("http://127.0.0.1:{}/api/client/{path}", state.env.port)
}

async fn execute(state: &State, discord_id: &str, command: OptionValue) -> anyhow::Result<String> {
    let db = state.database.write();
    if command.name == "link" {
        let code = Uuid::new_v4();
        sqlx::query("INSERT INTO discord_pairings(code,discord_id,expires) VALUES ($1,$2,now()+interval '10 minutes')
                     ON CONFLICT (discord_id) DO UPDATE SET code=$1,expires=EXCLUDED.expires")
            .bind(code).bind(discord_id).execute(db).await?;
        return Ok(format!(
            "Open Support → Discord in your panel and enter this one-time code with a scoped panel API key.\n`{code}`"
        ));
    }
    if command.name == "unlink" {
        let mut tx = db.begin().await?;
        sqlx::query("DELETE FROM discord_pairings WHERE discord_id=$1")
            .bind(discord_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM discord_links WHERE discord_id=$1")
            .bind(discord_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok("Your panel API key has been disconnected.".to_owned());
    }
    let encrypted: Option<String> =
        sqlx::query_scalar("SELECT api_key FROM discord_links WHERE discord_id=$1")
            .bind(discord_id)
            .fetch_optional(db)
            .await?;
    let Some(encrypted) = encrypted else {
        return Ok("Run /outback link to connect your panel API key.".to_owned());
    };
    let key = state.database.decrypt_base64(encrypted).await?;

    let response = if command.name == "servers" {
        HTTP.get(api_path(state, "servers?per_page=15"))
            .bearer_auth(&key)
            .send()
            .await?
    } else {
        let Some(server) = command.value("server").filter(|value| {
            Uuid::parse_str(value).is_ok()
                || (value.len() == 8 && value.bytes().all(|ch| ch.is_ascii_hexdigit()))
        }) else {
            return Ok("Enter a server ID from /outback servers or from the panel URL.".to_owned());
        };
        let server = format!("servers/{server}");
        let (method, path, body) = match command.name.as_str() {
            "start" | "stop" | "restart" => (
                Method::POST,
                format!("{server}/power"),
                Some(json!({"action":command.name})),
            ),
            "console" => (Method::GET, format!("{server}/logs?lines=30"), None),
            "command" => {
                let Some(text) = command
                    .value("text")
                    .filter(|text| !text.trim().is_empty() && !text.contains(['\r', '\n']))
                else {
                    return Ok("Enter one game console command.".to_owned());
                };
                (
                    Method::POST,
                    format!("{server}/command"),
                    Some(json!({"command":text})),
                )
            }
            _ => return Ok("Unknown server command.".to_owned()),
        };
        let mut request = HTTP
            .request(method, api_path(state, &path))
            .bearer_auth(&key);
        if let Some(body) = body {
            request = request.json(&body);
        }
        request.send().await?
    };
    if !response.status().is_success() {
        let message = match response.status() {
            StatusCode::UNAUTHORIZED => {
                "The API key is invalid, expired or revoked. Link a new key."
            }
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
                "Your key cannot perform this action on that server. Check its scope and your server access."
            }
            StatusCode::TOO_MANY_REQUESTS => {
                "The panel is rate limiting requests. Try again shortly."
            }
            _ => "The panel rejected the request. Check the server status in the panel.",
        };
        return Ok(message.to_owned());
    }
    match command.name.as_str() {
        "console" => {
            let mut response = response;
            let mut lines = Vec::new();
            while lines.len() < 16384 {
                let Some(chunk) = response.chunk().await? else {
                    break;
                };
                lines.extend_from_slice(&chunk[..chunk.len().min(16384 - lines.len())]);
            }
            if lines.is_empty() {
                return Ok("No console output is available.".to_owned());
            }
            let text = String::from_utf8_lossy(&lines).replace('`', "ˋ");
            let tail: String = text
                .chars()
                .rev()
                .take(850)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Ok(format!("```text\n{tail}\n```"))
        }
        "servers" => {
            let data: Value = response.json().await?;
            let lines: Vec<_> = data["servers"]["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let uuid = item["uuid"].as_str()?;
                    let name: String = item["name"]
                        .as_str()?
                        .chars()
                        .filter(|c| !c.is_control() && *c != '`')
                        .take(30)
                        .collect();
                    Some(format!("{name} · `{uuid}`"))
                })
                .collect();
            Ok(if lines.is_empty() {
                "No servers are visible to this API key.".to_owned()
            } else {
                lines.join("\n")
            })
        }
        _ => Ok("Server action sent.".to_owned()),
    }
}

#[derive(Deserialize)]
struct Link {
    code: Uuid,
    api_key: String,
}

async fn linked(state: GetState, user: GetUser) -> ApiResponseResult {
    let linked: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM discord_links WHERE user_uuid=$1)")
            .bind(user.uuid)
            .fetch_one(state.database.write())
            .await?;
    ApiResponse::new_serialized(json!({"linked":linked,"configured":configured()})).ok()
}

async fn link(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(input): Payload<Link>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    if !configured() {
        return Err(invalid("The Discord bot is not configured."));
    }
    state
        .cache
        .ratelimit("discord-link", 10, 300, user.uuid.to_string())
        .await?;
    let key = input.api_key.trim();
    if key.len() != 48 {
        return Err(invalid("Enter a valid panel API key."));
    }
    let Some((account, credential)) = User::by_api_key_cached(&state.database, key).await? else {
        return Err(invalid("Enter an active panel API key."));
    };
    if account.uuid != user.uuid
        || !credential.enabled
        || credential.unrestricted_admin
        || !credential.admin_permissions.is_empty()
    {
        return Err(invalid(
            "Use a scoped API key from your own account with server permissions only.",
        ));
    }
    let encrypted = state.database.encrypt_base64(key.to_owned()).await?;
    let mut tx = state.database.write().begin().await?;
    let discord_id: String = sqlx::query_scalar(
        "DELETE FROM discord_pairings WHERE code=$1 AND expires>now() RETURNING discord_id",
    )
    .bind(input.code)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| invalid("The Discord linking code is invalid or expired."))?;
    sqlx::query(
        "INSERT INTO discord_links(discord_id,user_uuid,api_key) VALUES ($1,$2,$3)
                 ON CONFLICT (discord_id) DO UPDATE SET user_uuid=$2,api_key=$3",
    )
    .bind(discord_id)
    .bind(user.uuid)
    .bind(encrypted.as_str())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

async fn unlink(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    sqlx::query("DELETE FROM discord_links WHERE user_uuid=$1")
        .bind(user.uuid)
        .execute(state.database.write())
        .await?;
    ApiResponse::new_serialized(json!({})).ok()
}

#[derive(Deserialize)]
struct Channels {
    server_purchase: String,
    server_delete: String,
    ticket_create: String,
}

#[derive(Deserialize, Serialize)]
struct Guild {
    id: String,
    name: String,
}

#[derive(Deserialize, Serialize)]
struct Channel {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: u8,
}

fn discord_unavailable() -> ApiResponse {
    ApiResponse::error(
        "Could not load Discord servers or channels. Check the bot credentials and access.",
    )
    .with_status(StatusCode::BAD_GATEWAY)
}

impl Bot {
    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        HTTP.get(format!("{DISCORD}/{path}"))
            .header("Authorization", format!("Bot {}", self.token))
    }
}

async fn guilds(bot: &Bot) -> anyhow::Result<Vec<Guild>> {
    let mut result = Vec::new();
    let mut after = 0u64;
    loop {
        let mut request = bot.get("users/@me/guilds").query(&[("limit", 200u64)]);
        if after != 0 {
            request = request.query(&[("after", after)]);
        }
        let page: Vec<Guild> = request.send().await?.error_for_status()?.json().await?;
        let next = page
            .iter()
            .filter_map(|item| item.id.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let done = page.len() < 200;
        result.extend(page);
        if done {
            break;
        }
        anyhow::ensure!(next > after, "Discord guild pagination did not advance");
        after = next;
    }
    result.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(result)
}

async fn guild_channels(bot: &Bot, guild: &str) -> Result<Vec<Channel>, ApiResponse> {
    if !snowflake(guild) {
        return Err(invalid("Choose a valid Discord server."));
    }
    let response = bot
        .get(&format!("guilds/{guild}/channels"))
        .send()
        .await
        .map_err(|_| discord_unavailable())?;
    if matches!(
        response.status(),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ) {
        return Err(
            ApiResponse::error("The bot cannot access that Discord server.")
                .with_status(StatusCode::NOT_FOUND),
        );
    }
    let mut channels: Vec<Channel> = response
        .error_for_status()
        .map_err(|_| discord_unavailable())?
        .json()
        .await
        .map_err(|_| discord_unavailable())?;
    channels.retain(|channel| matches!(channel.kind, 0 | 5));
    channels.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(channels)
}

async fn adopt_legacy_channels(state: &State, bot: &Bot) -> anyhow::Result<()> {
    #[derive(Deserialize)]
    struct LegacyChannel {
        guild_id: Option<String>,
    }
    let db = state.database.write();
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT event,channel_id FROM discord_channels WHERE guild_id=''")
            .fetch_all(db)
            .await?;
    for (event, channel_id) in rows {
        if !snowflake(&channel_id) {
            continue;
        }
        let response = bot.get(&format!("channels/{channel_id}")).send().await?;
        if matches!(
            response.status(),
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
        ) {
            continue;
        }
        let record: LegacyChannel = response.error_for_status()?.json().await?;
        let Some(guild) = record.guild_id.filter(|id| snowflake(id)) else {
            continue;
        };
        let mut tx = db.begin().await?;
        let claimed = sqlx::query(
            "DELETE FROM discord_channels WHERE guild_id='' AND event=$1 AND channel_id=$2",
        )
        .bind(&event)
        .bind(&channel_id)
        .execute(&mut *tx)
        .await?;
        if claimed.rows_affected() == 0 {
            continue;
        }
        let destination: String = sqlx::query_scalar(
            "INSERT INTO discord_channels (guild_id,event,channel_id) VALUES ($1,$2,$3)
             ON CONFLICT (guild_id,event) DO UPDATE SET channel_id=discord_channels.channel_id
             RETURNING channel_id",
        )
        .bind(&guild)
        .bind(&event)
        .bind(&channel_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO discord_notifications (guild_id,event,reference,channel_id,attempts,next_attempt)
             SELECT $1,event,reference,$2,attempts,next_attempt FROM discord_notifications WHERE guild_id='' AND event=$3
             ON CONFLICT (guild_id,event,reference) DO NOTHING",
        ).bind(&guild).bind(&destination).bind(&event).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM discord_notifications WHERE guild_id='' AND event=$1")
            .bind(&event)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

async fn channels(state: GetState, permission: GetPermissionManager) -> ApiResponseResult {
    permission.has_admin_permission("settings.update")?;
    let Some(bot) = BOT.as_ref() else {
        return ApiResponse::new_serialized(json!({"configured":false,"guilds":[]})).ok();
    };
    let guilds = guilds(bot).await.map_err(|_| discord_unavailable())?;
    if let Err(error) = adopt_legacy_channels(&state, bot).await {
        tracing::warn!(%error, "could not migrate old Discord channel settings");
    }
    ApiResponse::new_serialized(json!({"configured":true,"guilds":guilds})).ok()
}

async fn read_channels(
    state: GetState,
    permission: GetPermissionManager,
    Path(guild): Path<String>,
) -> ApiResponseResult {
    permission.has_admin_permission("settings.update")?;
    let bot = BOT.as_ref().ok_or_else(discord_unavailable)?;
    let available = guild_channels(bot, &guild).await?;
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT event,channel_id FROM discord_channels WHERE guild_id=$1")
            .bind(guild)
            .fetch_all(state.database.write())
            .await?;
    ApiResponse::new_serialized(json!({"channels":rows.into_iter().collect::<std::collections::HashMap<_,_>>(),"available":available})).ok()
}

async fn save_channels(
    state: GetState,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(guild): Path<String>,
    Payload(channels): Payload<Channels>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    permission.has_admin_permission("settings.update")?;
    let bot = BOT.as_ref().ok_or_else(discord_unavailable)?;
    let available = guild_channels(bot, &guild).await?;
    let mut tx = state.database.write().begin().await?;
    // Serialize edits to a single guild without coupling unrelated Discord servers.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 35912))")
        .bind(&guild)
        .execute(&mut *tx)
        .await?;
    for (event, id) in [
        ("server_purchase", channels.server_purchase),
        ("server_delete", channels.server_delete),
        ("ticket_create", channels.ticket_create),
    ] {
        let id = id.trim();
        if id.is_empty() {
            sqlx::query("DELETE FROM discord_channels WHERE guild_id=$1 AND event=$2")
                .bind(&guild)
                .bind(event)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM discord_notifications WHERE guild_id=$1 AND event=$2")
                .bind(&guild)
                .bind(event)
                .execute(&mut *tx)
                .await?;
        } else {
            if !available.iter().any(|channel| channel.id == id) {
                return Err(invalid(
                    "Choose a text or announcement channel in this Discord server.",
                ));
            }
            sqlx::query(
                "INSERT INTO discord_channels(guild_id,event,channel_id) VALUES ($1,$2,$3)
                         ON CONFLICT(guild_id,event) DO UPDATE SET channel_id=$3",
            )
            .bind(&guild)
            .bind(event)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE discord_notifications SET channel_id=$3 WHERE guild_id=$1 AND event=$2",
            )
            .bind(&guild)
            .bind(event)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

pub(crate) async fn notify(state: &State) -> anyhow::Result<()> {
    let db = state.database.write();
    sqlx::query("DELETE FROM discord_pairings WHERE expires <= now()")
        .execute(db)
        .await?;
    let Some(bot) = BOT.as_ref() else {
        return Ok(());
    };
    let _ = ADOPTED_LEGACY
        .get_or_try_init(|| adopt_legacy_channels(state, bot))
        .await;
    for _ in 0..5 {
        let row: Option<(String,String,Uuid,String,i32)> = sqlx::query_as(
            "UPDATE discord_notifications d SET attempts=attempts+1,next_attempt=now()+interval '2 minutes'
             WHERE (guild_id,event,reference)=(SELECT guild_id,event,reference FROM discord_notifications WHERE guild_id<>'' AND next_attempt<=now()
             ORDER BY next_attempt,event,reference LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING d.guild_id,d.event,d.reference,d.channel_id,d.attempts",
        ).fetch_optional(db).await?;
        let Some((guild, event, reference, channel, attempts)) = row else {
            break;
        };
        let label = EVENTS
            .iter()
            .find(|(key, _)| *key == event)
            .map(|(_, label)| *label)
            .unwrap_or("Panel event");
        let response = HTTP.post(format!("{DISCORD}/channels/{channel}/messages"))
            .header("Authorization",format!("Bot {}",bot.token))
            .json(&json!({"content":format!("{label}. Reference `{reference}`"),"allowed_mentions":{"parse":[]}}))
            .send().await;
        if matches!(response, Ok(response) if response.status().is_success()) || attempts >= 12 {
            sqlx::query("DELETE FROM discord_notifications WHERE guild_id=$1 AND event=$2 AND reference=$3 AND channel_id=$4")
                .bind(guild).bind(event).bind(reference).bind(channel)
                .execute(db)
                .await?;
        }
    }
    Ok(())
}

pub(super) fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route(
            "/interactions",
            post(interactions).layer(DefaultBodyLimit::max(16384)),
        )
        .with_state(state.clone())
}
pub(super) fn client_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(linked).post(link).delete(unlink))
        .with_state(state.clone())
}
pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(channels))
        .route("/guilds/{guild}", get(read_channels).put(save_channels))
        .with_state(state.clone())
}
