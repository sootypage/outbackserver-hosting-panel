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

async fn settings(pool: &PgPool) -> Result<Option<Settings>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM dns_settings WHERE id = 1")
        .fetch_optional(pool)
        .await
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
    id: &'a str,
    token: &'a str,
}

impl Zone<'_> {
    fn records_url(&self) -> String {
        format!(
            "https://api.cloudflare.com/client/v4/zones/{}/dns_records",
            self.id
        )
    }

    async fn records(&self, name: &str) -> anyhow::Result<Vec<Record>> {
        provider(
            HTTP.get(self.records_url())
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
            Some(record) => HTTP.patch(format!("{}/{}", self.records_url(), record.id)),
            None => HTTP.post(self.records_url()),
        };
        provider::<Value>(request.bearer_auth(self.token).json(&body)).await?;
        Ok(())
    }

    async fn remove(&self, records: &[Record], tag: &str) -> anyhow::Result<()> {
        for record in records.iter().filter(|r| r.comment.as_deref() == Some(tag)) {
            provider::<Value>(
                HTTP.delete(format!("{}/{}", self.records_url(), record.id))
                    .bearer_auth(self.token),
            )
            .await?;
        }
        Ok(())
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
    let config = settings(state.database.write()).await?.map(|row| json!({
        "zone_id": row.zone_id, "zone_name": row.zone_name, "suffix": row.suffix, "price": row.price,
        "enabled": row.enabled,
    }));
    let nodes: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT uuid, name, server_hostname FROM nodes WHERE server_hostname IS NOT NULL ORDER BY name"
    ).fetch_all(state.database.read()).await?;
    ApiResponse::new_serialized(json!({"configuration": config, "nodes": nodes})).ok()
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
    let current = settings(state.database.write()).await?;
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
    if current.as_ref().is_some_and(|row| row.zone_id != zone_id) {
        return Err(invalid(
            "The connected zone ID is fixed so existing DNS records can continue to be managed.",
        ));
    }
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
    let zone = Zone {
        id: &zone_id,
        token: &token,
    };
    zone.records(&suffix).await.map_err(|_| unavailable())?;
    let encrypted = state.database.encrypt(token).await?;
    let result = sqlx::query(
        "INSERT INTO dns_settings (id, zone_id, zone_name, suffix, token, price, enabled)
         VALUES (1,$1,$2,$3,$4,$5,$6)
         ON CONFLICT (id) DO UPDATE SET suffix=$3,token=$4,price=$5,enabled=$6
         WHERE dns_settings.zone_id = $1",
    )
    .bind(zone_id)
    .bind(zone_name)
    .bind(suffix)
    .bind(encrypted)
    .bind(data.price)
    .bind(data.enabled)
    .execute(state.database.write())
    .await?;
    if result.rows_affected() == 0 {
        return Err(error(
            StatusCode::CONFLICT,
            "A different zone was connected. Reload DNS settings.",
        ));
    }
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
    let config = settings(state.database.write())
        .await?
        .ok_or_else(|| invalid("Connect a DNS zone first."))?;
    let mut tx = state.database.write().begin().await?;
    let name: Option<String> =
        sqlx::query_scalar("SELECT server_hostname FROM nodes WHERE uuid = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    let name = name
        .filter(|name| within(&name.to_ascii_lowercase(), &config.zone_name))
        .ok_or_else(|| invalid("Set a public node subdomain inside the connected zone."))?
        .to_ascii_lowercase();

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
    let token = state.database.decrypt(config.token).await?;
    let zone = Zone {
        id: &config.zone_id,
        token: &token,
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
    let offer = settings(pool)
        .await?
        .filter(|config| config.enabled)
        .map(|config| json!({"suffix": config.suffix, "price": config.price}));
    ApiResponse::new_serialized(json!({
        "domains": domains, "credits": credits, "offer": offer, "target": node.server_hostname, "port": port,
    })).ok()
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DomainRequest {
    Managed { label: String, expected_price: i32 },
    Custom { name: String },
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
    let config: Option<Settings> =
        sqlx::query_as("SELECT * FROM dns_settings WHERE id = 1 FOR SHARE")
            .fetch_optional(&mut *tx)
            .await?;
    let (name, kind, status, price) = match data {
        DomainRequest::Managed {
            label,
            expected_price,
        } => {
            let config = config
                .filter(|config| config.enabled)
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
            (name, "managed", "pending", config.price)
        }
        DomainRequest::Custom { name } => {
            let name = hostname(&name)
                .ok_or_else(|| invalid("Enter a domain name without a scheme, path, or port."))?;
            if config.is_some_and(|row| within(&name, &row.suffix)) {
                return Err(invalid(
                    "Use the managed subdomain form for a name in the panel's DNS namespace.",
                ));
            }
            (name, "custom", "pending", 0)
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
        "INSERT INTO server_domains (uuid, server_uuid, user_uuid, name, kind, status, price, reservation)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$7 > 0) ON CONFLICT DO NOTHING RETURNING *"
    ).bind(id).bind(server.uuid).bind(user.uuid).bind(&name).bind(kind).bind(status).bind(price)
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
    let Some(config) = settings(pool).await? else {
        return Ok(());
    };
    let token = state.database.decrypt(config.token).await?;
    let zone = Zone {
        id: &config.zone_id,
        token: &token,
    };
    for _ in 0..5 {
        let mut tx = pool.begin().await?;
        let domain: Option<Domain> = sqlx::query_as(
            "SELECT d.* FROM server_domains d LEFT JOIN servers s ON s.uuid = d.server_uuid
             LEFT JOIN nodes n ON n.uuid = s.node_uuid
             WHERE d.kind='managed' AND d.next_attempt <= now() AND (
                 d.server_uuid IS NULL OR d.status IN ('pending','deleting') OR
                 (d.status='active' AND d.target IS DISTINCT FROM CASE
                     WHEN s.allocation_uuid IS NOT NULL THEN n.server_hostname END)
             ) ORDER BY d.next_attempt, d.uuid LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(domain) = domain else { break };
        let mut operation = sqlx::Acquire::begin(&mut tx).await?;
        match reconcile(&zone, &mut operation, &domain).await {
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
