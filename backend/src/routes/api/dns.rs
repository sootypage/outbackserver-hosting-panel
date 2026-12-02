use axum::{
    extract::Path,
    http::StatusCode,
    routing::{get, post},
};
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use shared::{
    GetState, Payload, State,
    models::{
        server::GetServer,
        user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator},
    },
    response::{ApiResponse, ApiResponseResult},
};
use sqlx::{PgPool, Postgres, Transaction};
use std::{net::IpAddr, sync::LazyLock, time::Duration};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

static HTTP: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(7))
        .build()
        .expect("valid DNS HTTP client")
});

#[derive(sqlx::FromRow)]
struct Settings {
    zone_id: String,
    zone_name: String,
    suffix: String,
    token: Vec<u8>,
    price: i32,
    enabled: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct Domain {
    uuid: Uuid,
    name: String,
    kind: String,
    status: String,
    target: Option<String>,
    #[serde(skip)]
    server_uuid: Option<Uuid>,
    #[serde(skip)]
    user_uuid: Uuid,
    #[serde(skip)]
    price: i32,
    #[serde(skip)]
    reservation: bool,
    #[serde(skip)]
    provider: String,
    #[serde(skip)]
    dns_zone_id: Option<String>,
}

struct CustomConfig {
    endpoint: String,
    token: String,
    suffixes: Vec<String>,
}

static CUSTOM: LazyLock<Option<CustomConfig>> = LazyLock::new(|| {
    let endpoint = reqwest::Url::parse(&std::env::var("OUTBACK_DNS_API_URL").ok()?).ok()?;
    if !matches!(endpoint.scheme(), "http" | "https")
        || endpoint.host_str().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return None;
    }
    let token = std::env::var("OUTBACK_DNS_API_TOKEN")
        .ok()?
        .trim()
        .to_owned();
    let suffixes: Vec<_> = std::env::var("OUTBACK_DNS_SUFFIXES")
        .ok()?
        .split(',')
        .filter_map(hostname)
        .filter(|suffix| suffix.len() <= 190)
        .collect();
    if token.is_empty() || suffixes.is_empty() {
        return None;
    }
    Some(CustomConfig {
        endpoint: endpoint.as_str().trim_end_matches('/').to_owned(),
        token,
        suffixes,
    })
});

#[derive(Serialize)]
pub(super) struct Offer<'a> {
    suffix: &'a str,
    price: i32,
    #[serde(skip)]
    provider: &'static str,
    #[serde(skip)]
    zone_id: Option<&'a str>,
}

fn offers(config: &[Settings], free: bool) -> Vec<Offer<'_>> {
    let mut offers: Vec<_> = CUSTOM
        .as_ref()
        .into_iter()
        .flat_map(|config| &config.suffixes)
        .map(|suffix| Offer {
            suffix,
            price: 0,
            provider: "custom",
            zone_id: None,
        })
        .collect();
    for config in config.iter().filter(|config| config.enabled) {
        if offers.iter().any(|offer| offer.suffix == config.suffix) {
            continue;
        }
        offers.push(Offer {
            suffix: &config.suffix,
            price: if free { 0 } else { config.price },
            provider: "cloudflare",
            zone_id: Some(&config.zone_id),
        });
    }
    offers
}

pub(super) async fn free_offers(pool: &PgPool) -> Result<Value, sqlx::Error> {
    Ok(json!(offers(&settings(pool).await?, true)))
}

#[derive(Deserialize)]
pub(super) struct FreeSubdomain {
    label: String,
    suffix: String,
}

pub(super) async fn reserve_free_subdomain(
    tx: &mut Transaction<'_, Postgres>,
    order: Uuid,
    user: Uuid,
    request: FreeSubdomain,
) -> Result<(), ApiResponse> {
    let config: Vec<Settings> =
        sqlx::query_as("SELECT * FROM dns_settings ORDER BY suffix FOR SHARE")
            .fetch_all(&mut **tx)
            .await?;
    let offer = offers(&config, true)
        .into_iter()
        .find(|offer| offer.suffix == request.suffix)
        .ok_or_else(|| invalid("Select an available hosting domain."))?;
    let label = request.label.trim().to_ascii_lowercase();
    if !label_ok(&label) {
        return Err(invalid("Enter a valid subdomain label."));
    }
    let name = hostname(&format!("{label}.{}", offer.suffix))
        .ok_or_else(|| invalid("Use a shorter subdomain label."))?;
    let result = sqlx::query("INSERT INTO server_domains (uuid, shop_order_uuid, user_uuid, name, kind, status, provider,dns_zone_id)
        SELECT $1,$2,$3,$4,'managed','pending',$5,$6
        WHERE NOT EXISTS (SELECT 1 FROM nodes WHERE lower(server_hostname)=$4)
        ON CONFLICT DO NOTHING")
        .bind(Uuid::new_v4()).bind(order).bind(user).bind(name).bind(offer.provider).bind(offer.zone_id).execute(&mut **tx).await?;
    if result.rows_affected() == 0 {
        return Err(error(
            StatusCode::CONFLICT,
            "That subdomain is already in use.",
        ));
    }
    Ok(())
}

fn error(status: StatusCode, message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(status)
}

fn invalid(message: &str) -> ApiResponse {
    error(StatusCode::BAD_REQUEST, message)
}

fn unavailable() -> ApiResponse {
    error(
        StatusCode::BAD_GATEWAY,
        "DNS provider unavailable or permission denied. Check the zone and API token.",
    )
}

fn label_ok(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn hostname(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('.').to_ascii_lowercase();
    (input.len() <= 237
        && input.contains('.')
        && input.parse::<IpAddr>().is_err()
        && input.split('.').all(label_ok))
    .then_some(input)
}

fn within(name: &str, zone: &str) -> bool {
    name == zone
        || name
            .strip_suffix(zone)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn owner(server: &GetServer, user: &GetUser) -> Result<(), ApiResponse> {
    if server.owner.uuid != user.uuid {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Only the server owner can manage subdomains.",
        ));
    }
    Ok(())
}

async fn settings(pool: &PgPool) -> Result<Vec<Settings>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM dns_settings ORDER BY suffix,zone_id")
        .fetch_all(pool)
        .await
}

fn cloudflare_zone<'a>(config: &'a [Settings], name: &str) -> Option<&'a Settings> {
    config
        .iter()
        .filter(|zone| within(name, &zone.zone_name))
        .max_by_key(|zone| zone.zone_name.len())
}

async fn provider<T: DeserializeOwned>(request: RequestBuilder) -> anyhow::Result<T> {
    #[derive(Deserialize)]
    struct Envelope<T> {
        success: bool,
        result: T,
    }
    let response = request
        .send()
        .await?
        .error_for_status()?
        .json::<Envelope<T>>()
        .await?;
    anyhow::ensure!(response.success, "DNS provider rejected the request");
    Ok(response.result)
}

#[derive(Deserialize)]
struct Record {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    content: String,
    proxied: Option<bool>,
    comment: Option<String>,
}

struct Zone<'a> {
    url: String,
    token: &'a str,
}

impl<'a> Zone<'a> {
    fn cloudflare(id: &str, token: &'a str) -> Self {
        Self {
            url: format!("https://api.cloudflare.com/client/v4/zones/{id}/dns_records"),
            token,
        }
    }

    fn custom(config: &'a CustomConfig) -> Self {
        Self {
            url: config.endpoint.clone(),
            token: &config.token,
        }
    }

    async fn records(&self, name: &str) -> anyhow::Result<Vec<Record>> {
        provider(
            HTTP.get(&self.url)
                .bearer_auth(self.token)
                .query(&[("name.exact", name), ("per_page", "100")]),
        )
        .await
    }

    async fn publish(
        &self,
        name: &str,
        kind: &str,
        target: &str,
        tag: &str,
        existing: Option<&Record>,
    ) -> anyhow::Result<()> {
        let body = json!({"type": kind, "name": name, "content": target, "comment": tag, "ttl": 300, "proxied": false});
        let request = match existing {
            Some(record)
                if record
                    .content
                    .trim_end_matches('.')
                    .eq_ignore_ascii_case(target)
                    && record.proxied != Some(true) =>
            {
                return Ok(());
            }
            Some(record) => HTTP.patch(self.record_url(&record.id)?),
            None => HTTP.post(&self.url),
        };
        provider::<Value>(request.bearer_auth(self.token).json(&body)).await?;
        Ok(())
    }

    async fn remove(&self, records: &[Record], tag: &str) -> anyhow::Result<()> {
        for record in records.iter().filter(|r| r.comment.as_deref() == Some(tag)) {
            provider::<Value>(
                HTTP.delete(self.record_url(&record.id)?)
                    .bearer_auth(self.token),
            )
            .await?;
        }
        Ok(())
    }

    fn record_url(&self, id: &str) -> anyhow::Result<reqwest::Url> {
        anyhow::ensure!(
            !id.is_empty() && id != "." && id != "..",
            "Invalid DNS record ID"
        );
        let mut url = reqwest::Url::parse(&self.url)?;
        url.path_segments_mut()
            .map_err(|_| anyhow::anyhow!("Invalid DNS API URL"))?
            .push(id);
        Ok(url)
    }
}

#[derive(Deserialize)]
struct SaveSettings {
    zone_id: String,
    suffix: String,
    token: Option<String>,
    price: i32,
    enabled: bool,
}

async fn admin_settings(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
    permissions.has_admin_permission("settings.update")?;
    let config: Vec<_> = settings(state.database.write()).await?.into_iter().map(|row| json!({
        "zone_id": row.zone_id, "zone_name": row.zone_name, "suffix": row.suffix, "price": row.price,
        "enabled": row.enabled,
    })).collect();
    let nodes: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT uuid, name, server_hostname FROM nodes WHERE server_hostname IS NOT NULL ORDER BY name"
    ).fetch_all(state.database.read()).await?;
    let custom_suffixes = CUSTOM
        .as_ref()
        .map(|config| config.suffixes.as_slice())
        .unwrap_or_default();
    ApiResponse::new_serialized(
        json!({"configurations": config, "nodes": nodes, "custom_suffixes": custom_suffixes}),
    )
    .ok()
}

async fn save_settings(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(data): Payload<SaveSettings>,
) -> ApiResponseResult {
    permissions.has_admin_permission("settings.update")?;
    super::shop::interactive(auth, impersonator)?;
    let zone_id = data.zone_id.trim().to_ascii_lowercase();
    if zone_id.len() != 32
        || !zone_id.bytes().all(|b| b.is_ascii_hexdigit())
        || !(0..=9_999_999).contains(&data.price)
    {
        return Err(invalid(
            "Enter a valid Cloudflare zone ID and price in cents.",
        ));
    }
    let suffix = hostname(&data.suffix)
        .filter(|s| s.len() <= 190)
        .ok_or_else(|| invalid("Enter the DNS suffix for customer subdomains."))?;
    let current: Option<Settings> = sqlx::query_as("SELECT * FROM dns_settings WHERE zone_id=$1")
        .bind(&zone_id)
        .fetch_optional(state.database.write())
        .await?;
    let token = if let Some(token) = data.token.filter(|t| !t.trim().is_empty()) {
        let token = token.trim();
        if token.len() > 256
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(invalid("Enter a valid Cloudflare API token."));
        }
        token.to_owned()
    } else if let Some(row) = &current {
        state.database.decrypt(row.token.clone()).await?.to_string()
    } else {
        return Err(invalid("Enter a Cloudflare API token."));
    };
    #[derive(Deserialize)]
    struct ZoneInfo {
        name: String,
    }
    let info: ZoneInfo = provider(
        HTTP.get(format!(
            "https://api.cloudflare.com/client/v4/zones/{zone_id}"
        ))
        .bearer_auth(&token),
    )
    .await
    .map_err(|_| unavailable())?;
    let zone_name = info.name.to_ascii_lowercase();
    if !within(&suffix, &zone_name) {
        return Err(invalid(
            "The subdomain suffix must be inside the connected zone.",
        ));
    }
    let zone = Zone::cloudflare(&zone_id, &token);
    zone.records(&suffix).await.map_err(|_| unavailable())?;
    let encrypted = state.database.encrypt(token).await?;
    let result = sqlx::query(
        "INSERT INTO dns_settings (zone_id, zone_name, suffix, token, price, enabled)
         VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (zone_id) DO UPDATE SET zone_name=$2,suffix=$3,token=$4,price=$5,enabled=$6",
    )
    .bind(zone_id)
    .bind(zone_name)
    .bind(suffix)
    .bind(encrypted)
    .bind(data.price)
    .bind(data.enabled)
    .execute(state.database.write())
    .await;
    if result.as_ref().is_err_and(|err| {
        err.as_database_error()
            .is_some_and(|err| err.is_unique_violation())
    }) {
        return Err(error(
            StatusCode::CONFLICT,
            "That subdomain suffix is already configured.",
        ));
    }
    result?;
    ApiResponse::new_serialized(json!({"connected": true})).ok()
}

#[derive(Deserialize)]
struct PublishNode {
    ip: IpAddr,
}

async fn publish_node(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(data): Payload<PublishNode>,
) -> ApiResponseResult {
    permissions.has_admin_permission("settings.update")?;
    super::shop::interactive(auth, impersonator)?;
    let config = settings(state.database.write()).await?;
    let mut tx = state.database.write().begin().await?;
    let name: Option<String> =
        sqlx::query_scalar("SELECT server_hostname FROM nodes WHERE uuid = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    let name = name
        .and_then(|name| hostname(&name))
        .ok_or_else(|| invalid("Set a public node subdomain inside a configured DNS zone."))?;

    let kind = match data.ip {
        IpAddr::V4(ip)
            if !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_unspecified()
                && !ip.is_broadcast()
                && !ip.is_multicast() =>
        {
            "A"
        }
        IpAddr::V6(ip)
            if !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_unique_local()
                && !ip.is_unicast_link_local()
                && ip.to_ipv4_mapped().is_none() =>
        {
            "AAAA"
        }
        _ => return Err(invalid("Enter the node's public IPv4 or IPv6 address.")),
    };
    let token;
    let zone = if let Some(custom) = CUSTOM
        .as_ref()
        .filter(|custom| custom.suffixes.iter().any(|suffix| within(&name, suffix)))
    {
        Zone::custom(custom)
    } else if let Some(config) = cloudflare_zone(&config, &name) {
        token = state.database.decrypt(config.token.clone()).await?;
        Zone::cloudflare(&config.zone_id, &token)
    } else {
        return Err(invalid(
            "Set a public node subdomain inside a configured DNS zone.",
        ));
    };
    let records = zone.records(&name).await.map_err(|_| unavailable())?;
    let tag = format!("calagopus-node-{id}");
    let relevant = records
        .iter()
        .filter(|r| r.kind == kind || r.kind == "CNAME")
        .collect::<Vec<_>>();
    if relevant
        .iter()
        .any(|r| r.comment.as_deref() != Some(&tag) || r.kind != kind)
    {
        return Err(error(
            StatusCode::CONFLICT,
            "A conflicting DNS record already exists for this node.",
        ));
    }
    let target = data.ip.to_string();
    zone.publish(&name, kind, &target, &tag, relevant.first().copied())
        .await
        .map_err(|_| unavailable())?;
    tx.commit().await?;
    ApiResponse::new_serialized(json!({"name": name, "type": kind, "target": target})).ok()
}

async fn list_domains(state: GetState, server: GetServer, user: GetUser) -> ApiResponseResult {
    owner(&server, &user)?;
    let pool = state.database.write();
    let node = server.node.fetch_cached(&state.database).await?;
    let port = server
        .allocation
        .as_ref()
        .map(|entry| entry.allocation.port);
    let domains: Vec<Domain> =
        sqlx::query_as("SELECT * FROM server_domains WHERE server_uuid = $1 ORDER BY created")
            .bind(server.uuid)
            .fetch_all(pool)
            .await?;
    let credits: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(amount),0) FROM shop_credit_entries WHERE user_uuid = $1",
    )
    .bind(user.uuid)
    .fetch_one(pool)
    .await?;
    let config = settings(pool).await?;
    let offers = offers(
        &config,
        server
            .labels
            .contains_key(shared::models::node::FREE_SERVER_LABEL),
    );
    ApiResponse::new_serialized(json!({
        "domains": domains, "credits": credits, "offer": offers.first(), "offers": offers, "target": node.server_hostname, "port": port,
    })).ok()
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DomainRequest {
    Managed {
        label: String,
        expected_price: i32,
        suffix: Option<String>,
    },
    Custom {
        name: String,
    },
}

async fn add_domain(
    state: GetState,
    server: GetServer,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(data): Payload<DomainRequest>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    owner(&server, &user)?;
    if server.allocation.is_none()
        || server
            .node
            .fetch_cached(&state.database)
            .await?
            .server_hostname
            .is_none()
    {
        return Err(invalid(
            "This server needs an assigned port and a public node hostname.",
        ));
    }
    let mut tx = state.database.write().begin().await?;
    let locked_owner: Uuid =
        sqlx::query_scalar("SELECT owner_uuid FROM servers WHERE uuid = $1 FOR UPDATE")
            .bind(server.uuid)
            .fetch_one(&mut *tx)
            .await?;
    if locked_owner != user.uuid {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Only the server owner can manage subdomains.",
        ));
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM server_domains WHERE server_uuid = $1")
            .bind(server.uuid)
            .fetch_one(&mut *tx)
            .await?;
    if count >= 10 {
        return Err(invalid(
            "Remove a domain before adding another. Each server can hold up to 10.",
        ));
    }
    let config: Vec<Settings> =
        sqlx::query_as("SELECT * FROM dns_settings ORDER BY suffix FOR SHARE")
            .fetch_all(&mut *tx)
            .await?;
    let free = server
        .labels
        .contains_key(shared::models::node::FREE_SERVER_LABEL);
    let (name, kind, status, price, provider, zone_id) = match data {
        DomainRequest::Managed {
            label,
            expected_price,
            suffix,
        } => {
            let config = offers(&config, free)
                .into_iter()
                .find(|offer| {
                    suffix
                        .as_deref()
                        .is_none_or(|suffix| suffix == offer.suffix)
                })
                .ok_or_else(|| invalid("Managed subdomains are currently unavailable."))?;
            let label = label.trim().to_ascii_lowercase();
            if !label_ok(&label) {
                return Err(invalid(
                    "Use a single DNS label with up to 63 letters, numbers, or hyphens.",
                ));
            }
            if expected_price != config.price {
                return Err(invalid(
                    "The price changed. Reload the Subdomains tab to check the new price.",
                ));
            }
            let name = hostname(&format!("{label}.{}", config.suffix))
                .ok_or_else(|| invalid("Use a shorter subdomain name."))?;
            if free {
                let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM server_domains WHERE server_uuid=$1 AND kind='managed' AND status <> 'unavailable')")
                    .bind(server.uuid).fetch_one(&mut *tx).await?;
                if exists {
                    return Err(invalid("A free server can have one hosting subdomain."));
                }
            }
            (
                name,
                "managed",
                "pending",
                config.price,
                config.provider,
                config.zone_id,
            )
        }
        DomainRequest::Custom { name } => {
            let name = hostname(&name)
                .ok_or_else(|| invalid("Enter a domain name without a scheme, path, or port."))?;
            if config.iter().any(|row| within(&name, &row.suffix))
                || CUSTOM.as_ref().is_some_and(|custom| {
                    custom.suffixes.iter().any(|suffix| within(&name, suffix))
                })
            {
                return Err(invalid(
                    "Use the managed subdomain form for a name in the panel's DNS namespace.",
                ));
            }
            (name, "custom", "pending", 0, "cloudflare", None)
        }
    };
    if kind == "managed" {
        let node_name: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM nodes WHERE lower(server_hostname) = $1)",
        )
        .bind(&name)
        .fetch_one(&mut *tx)
        .await?;
        if node_name {
            return Err(error(
                StatusCode::CONFLICT,
                "That name is reserved for a node.",
            ));
        }
    }
    let id = Uuid::new_v4();
    let value: Option<Domain> = sqlx::query_as(
        "INSERT INTO server_domains (uuid, server_uuid, user_uuid, name, kind, status, price, reservation, provider,dns_zone_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$7 > 0,$8,$9) ON CONFLICT DO NOTHING RETURNING *"
    ).bind(id).bind(server.uuid).bind(user.uuid).bind(&name).bind(kind).bind(status).bind(price)
     .bind(provider).bind(zone_id)
     .fetch_optional(&mut *tx).await?;
    let domain =
        value.ok_or_else(|| error(StatusCode::CONFLICT, "That domain name is already in use."))?;
    if price > 0 {
        let balance = super::shop::lock_balance(&mut tx, user.uuid).await?;
        if balance < i64::from(price) {
            return Err(invalid(
                "There are not enough account credits for this subdomain.",
            ));
        }
        sqlx::query("INSERT INTO shop_credit_entries (uuid,user_uuid,amount) VALUES ($1,$2,$3)")
            .bind(id)
            .bind(user.uuid)
            .bind(-price)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    ApiResponse::new_serialized(domain).ok()
}

async fn refund(tx: &mut Transaction<'_, Postgres>, domain: &Domain) -> Result<(), sqlx::Error> {
    if domain.reservation {
        super::shop::lock_balance(tx, domain.user_uuid).await?;
        sqlx::query("INSERT INTO shop_credit_entries (uuid,user_uuid,amount) VALUES ($1,$2,$3)")
            .bind(Uuid::new_v4())
            .bind(domain.user_uuid)
            .bind(domain.price)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn remove_domain(
    state: GetState,
    server: GetServer,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path((_, id)): Path<(String, Uuid)>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    owner(&server, &user)?;
    let mut tx = state.database.write().begin().await?;
    let domain: Domain = sqlx::query_as(
        "SELECT * FROM server_domains WHERE uuid = $1 AND server_uuid = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(server.uuid)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| error(StatusCode::NOT_FOUND, "Domain not found."))?;
    if domain.kind == "managed" && domain.status != "unavailable" {
        refund(&mut tx, &domain).await?;
        sqlx::query("UPDATE server_domains SET status='deleting',next_attempt=now(),reservation=false WHERE uuid = $1")
            .bind(id).execute(&mut *tx).await?;
    } else {
        sqlx::query("DELETE FROM server_domains WHERE uuid = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

#[derive(Deserialize)]
struct Answer {
    name: String,
    #[serde(rename = "type")]
    kind: u16,
    data: String,
}

async fn dns_answers(name: &str, kind: &str, number: u16) -> anyhow::Result<Vec<String>> {
    resolve_dns(name, kind, number, true).await
}

async fn resolve_dns(
    name: &str,
    kind: &str,
    number: u16,
    exact: bool,
) -> anyhow::Result<Vec<String>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Response {
        status: u8,
        #[serde(default)]
        answer: Vec<Answer>,
    }
    let answer = HTTP
        .get("https://cloudflare-dns.com/dns-query")
        .header("accept", "application/dns-json")
        .query(&[("name", name), ("type", kind)])
        .send()
        .await?
        .error_for_status()?
        .json::<Response>()
        .await?;
    anyhow::ensure!(matches!(answer.status, 0 | 3), "public DNS lookup failed");
    Ok(answer
        .answer
        .into_iter()
        .filter(|a| {
            a.kind == number && (!exact || a.name.trim_end_matches('.').eq_ignore_ascii_case(name))
        })
        .map(|a| a.data)
        .collect())
}

async fn verify_domain(
    state: GetState,
    server: GetServer,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path((_, id)): Path<(String, Uuid)>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    owner(&server, &user)?;
    let pool = state.database.write();
    let node = server.node.fetch_cached(&state.database).await?;
    let target = node
        .server_hostname
        .as_deref()
        .ok_or_else(|| invalid("The node has no public hostname."))?;
    let name: String = sqlx::query_scalar(
        "SELECT name FROM server_domains WHERE uuid = $1 AND server_uuid = $2 AND kind = 'custom'",
    )
    .bind(id)
    .bind(server.uuid)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| error(StatusCode::NOT_FOUND, "Custom domain not found."))?;
    let challenge = format!("calagopus={id}");
    let lookup_error = |_| {
        error(
            StatusCode::BAD_GATEWAY,
            "Public DNS lookup failed. Try again shortly.",
        )
    };
    if !dns_answers(&format!("_calagopus.{name}"), "TXT", 16)
        .await
        .map_err(lookup_error)?
        .iter()
        .any(|value| value.trim_matches('"') == challenge)
    {
        return Err(invalid(
            "The verification TXT record is not visible yet. Check the name and value, then try again.",
        ));
    }
    if !points_to_node(&name, target).await.map_err(lookup_error)? {
        return Err(invalid(
            "This domain does not point to the node yet. Check the DNS target and retry after DNS updates.",
        ));
    }
    let domain: Domain = sqlx::query_as(
        "UPDATE server_domains SET status='active',target=$3 WHERE uuid=$1 AND server_uuid=$2 AND kind='custom' RETURNING *"
    ).bind(id).bind(server.uuid).bind(target).fetch_optional(pool).await?
     .ok_or_else(|| error(StatusCode::NOT_FOUND, "Custom domain not found."))?;
    ApiResponse::new_serialized(domain).ok()
}

async fn points_to_node(name: &str, target: &str) -> anyhow::Result<bool> {
    let cnames = dns_answers(name, "CNAME", 5).await?;
    if !cnames.is_empty() {
        return Ok(cnames
            .iter()
            .all(|value| value.trim_end_matches('.').eq_ignore_ascii_case(target)));
    }
    // Apex aliases can be flattened by the customer's DNS provider.
    let (a, aaaa, target_a, target_aaaa) = tokio::try_join!(
        dns_answers(name, "A", 1),
        dns_answers(name, "AAAA", 28),
        resolve_dns(target, "A", 1, false),
        resolve_dns(target, "AAAA", 28, false),
    )?;
    Ok((!a.is_empty() || !aaaa.is_empty())
        && a.iter().all(|ip| target_a.contains(ip))
        && aaaa.iter().all(|ip| target_aaaa.contains(ip)))
}

pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(admin_settings).put(save_settings))
        .route("/nodes/{id}", post(publish_node))
        .with_state(state.clone())
}

pub(super) fn server_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(list_domains).post(add_domain))
        .route("/{id}", axum::routing::delete(remove_domain))
        .route("/{id}/verify", post(verify_domain))
        .with_state(state.clone())
}

async fn reconcile(
    zone: &Zone<'_>,
    tx: &mut Transaction<'_, Postgres>,
    domain: &Domain,
) -> anyhow::Result<()> {
    let target: Option<String> = sqlx::query_scalar(
        "SELECT n.server_hostname FROM servers s JOIN nodes n ON n.uuid = s.node_uuid
         WHERE s.uuid = $1 AND s.allocation_uuid IS NOT NULL",
    )
    .bind(domain.server_uuid)
    .fetch_optional(&mut **tx)
    .await?
    .flatten();
    let records = zone.records(&domain.name).await?;
    let tag = format!("calagopus-server-{}", domain.uuid);
    if domain.status == "deleting" || domain.server_uuid.is_none() {
        zone.remove(&records, &tag).await?;
        refund(tx, domain).await?;
        sqlx::query("DELETE FROM server_domains WHERE uuid = $1")
            .bind(domain.uuid)
            .execute(&mut **tx)
            .await?;
    } else if records.iter().any(|r| r.comment.as_deref() != Some(&tag))
        || target
            .as_deref()
            .is_some_and(|target| target.eq_ignore_ascii_case(&domain.name))
    {
        zone.remove(&records, &tag).await?;
        refund(tx, domain).await?;
        sqlx::query(
            "UPDATE server_domains SET status='unavailable',reservation=false WHERE uuid = $1",
        )
        .bind(domain.uuid)
        .execute(&mut **tx)
        .await?;
    } else if let Some(target) = target {
        let existing = records.iter().find(|r| r.comment.as_deref() == Some(&tag));
        zone.publish(&domain.name, "CNAME", &target, &tag, existing)
            .await?;
        if domain.price > 0 && domain.reservation {
            sqlx::query(
                "INSERT INTO billing_domain_purchases (uuid,user_uuid,name,amount,currency)
                 VALUES ($1,$2,$3,$4,'aud') ON CONFLICT (uuid) DO NOTHING",
            )
            .bind(domain.uuid)
            .bind(domain.user_uuid)
            .bind(&domain.name)
            .bind(domain.price)
            .execute(&mut **tx)
            .await?;
        }
        sqlx::query(
            "UPDATE server_domains SET status='active',reservation=false,target=$2 WHERE uuid = $1",
        )
        .bind(domain.uuid)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    } else {
        zone.remove(&records, &tag).await?;
        sqlx::query("UPDATE server_domains SET target=NULL WHERE uuid = $1")
            .bind(domain.uuid)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(crate) async fn process_queue(state: &State) -> anyhow::Result<()> {
    let pool = state.database.write();
    sqlx::query("DELETE FROM server_domains WHERE server_uuid IS NULL AND (kind='custom' OR status='unavailable')")
        .execute(pool).await?;
    sqlx::query("DELETE FROM server_domains d USING shop_orders o WHERE o.uuid=d.shop_order_uuid AND o.status IN ('failed','expired','refund_required')")
        .execute(pool).await?;
    let config = settings(pool).await?;
    for _ in 0..5 {
        let mut tx = pool.begin().await?;
        let domain: Option<Domain> = sqlx::query_as(
            "SELECT d.* FROM server_domains d LEFT JOIN servers s ON s.uuid = d.server_uuid
             LEFT JOIN nodes n ON n.uuid = s.node_uuid
             WHERE d.kind='managed' AND d.shop_order_uuid IS NULL AND d.next_attempt <= now() AND (
                 d.server_uuid IS NULL OR d.status IN ('pending','deleting') OR
                 (d.status='active' AND d.target IS DISTINCT FROM CASE
                     WHEN s.allocation_uuid IS NOT NULL THEN n.server_hostname END)
             ) ORDER BY d.next_attempt, d.uuid LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(domain) = domain else { break };
        let mut operation = sqlx::Acquire::begin(&mut tx).await?;
        let token;
        let zone = if domain.provider == "custom" {
            CUSTOM
                .as_ref()
                .filter(|custom| {
                    custom
                        .suffixes
                        .iter()
                        .any(|suffix| within(&domain.name, suffix))
                })
                .map(Zone::custom)
        } else if let Some(config) = match &domain.dns_zone_id {
            Some(id) => config.iter().find(|zone| zone.zone_id == *id),
            None => cloudflare_zone(&config, &domain.name),
        } {
            token = state.database.decrypt(config.token.clone()).await?;
            Some(Zone::cloudflare(&config.zone_id, &token))
        } else {
            None
        };
        let outcome = match zone {
            Some(zone) => reconcile(&zone, &mut operation, &domain).await,
            None => Err(anyhow::anyhow!(
                "DNS provider for this domain is unavailable"
            )),
        };
        match outcome {
            Ok(()) => operation.commit().await?,
            Err(err) => {
                operation.rollback().await?;
                tracing::warn!(domain = %domain.uuid, error = %err, "DNS change will retry");
            }
        }
        sqlx::query(
            "UPDATE server_domains SET next_attempt=now()+interval '1 minute' WHERE uuid = $1",
        )
        .bind(domain.uuid)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    Ok(())
}
