use super::shop::{self, Order, Payment, Resources};
use axum::{
    extract::Path,
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Datelike, Duration, Months, Utc};
use compact_str::ToCompactString;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shared::{
    GetRequestHost, GetState, Payload, State,
    jwt::BasePayload,
    models::{
        BaseModel, ByUuid, DeletableModel, invalidate_cache_keys,
        server::{DeleteServerOptions, Server},
        user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator},
    },
    response::{ApiResponse, ApiResponseResult},
};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

const VALID_CURRENCIES: &[&str] = &[
    "aud", "usd", "eur", "nzd", "gbp", "cad", "sgd", "chf", "sek", "nok", "dkk", "hkd", "pln",
    "mxn",
];

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
pub(super) enum Period {
    #[default]
    #[serde(rename = "30_days")]
    Days30,
    #[serde(rename = "3_months")]
    Months3,
    #[serde(rename = "6_months")]
    Months6,
    #[serde(rename = "1_year")]
    Year,
}

impl Period {
    fn multiplier(self) -> i64 {
        match self {
            Self::Days30 => 1,
            Self::Months3 => 3,
            Self::Months6 => 6,
            Self::Year => 12,
        }
    }
    fn end(self, start: DateTime<Utc>) -> DateTime<Utc> {
        match self {
            Self::Days30 => start + Duration::days(30),
            _ => start + Months::new(self.multiplier() as u32),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct BilledUpgrade {
    pub id: Uuid,
    pub name: String,
    pub price: i32,
    pub resources: Resources,
    #[serde(default)]
    pub extra_ports: i32,
    pub cancel_at: Option<DateTime<Utc>>,
    pub ended: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Terms {
    pub period: Period,
    pub currency: String,
    pub base_price: i32,
    pub upgrades: Vec<BilledUpgrade>,
}

#[derive(sqlx::FromRow, Serialize)]
struct Service {
    uuid: Uuid,
    server_uuid: Option<Uuid>,
    #[serde(skip)]
    root_uuid: Uuid,
    user_uuid: Uuid,
    starts_at: DateTime<Utc>,
    paid_until: Option<DateTime<Utc>>,
    cancel_at: Option<DateTime<Utc>>,
    cancel_requested_at: Option<DateTime<Utc>>,
    locked_at: Option<DateTime<Utc>>,
    delete_after: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    deleting: bool,
    upgrades: Json<Vec<BilledUpgrade>>,
    #[serde(skip)]
    suspended_servers: Json<Vec<Uuid>>,
    #[serde(skip)]
    sync_pending: Json<Vec<Uuid>>,
}

impl Service {
    fn access_until(&self) -> Option<DateTime<Utc>> {
        self.paid_until
            .map(|until| self.cancel_at.unwrap_or(until).min(until))
    }
    fn next_boundary(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let until = self.paid_until?;
        if until <= self.starts_at + Duration::days(30) {
            return Some(until);
        }
        let elapsed_months = ((now.year() - self.starts_at.year()) * 12 + now.month() as i32
            - self.starts_at.month() as i32)
            .max(0) as u32;
        Some(
            (elapsed_months..=elapsed_months + 1)
                .filter_map(|n| self.starts_at.checked_add_months(Months::new(n)))
                .find(|candidate| *candidate > now)
                .unwrap_or(until)
                .min(until),
        )
    }
}

fn invalid(message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(StatusCode::BAD_REQUEST)
}
fn conflict(message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(StatusCode::CONFLICT)
}
fn missing() -> ApiResponse {
    ApiResponse::error("Billing service not found.").with_status(StatusCode::NOT_FOUND)
}

pub(super) fn aud() -> String {
    "aud".to_owned()
}

pub(super) async fn currencies(pool: &PgPool) -> Result<Vec<(String, i32)>, sqlx::Error> {
    let mut rates = vec![(aud(), 10_000)];
    let additional = sqlx::query_as(
        "SELECT code,rate FROM billing_currencies WHERE code <> 'aud' AND rate > 0 ORDER BY code",
    )
    .fetch_all(pool)
    .await?;
    rates.extend(additional);
    Ok(rates)
}

pub(super) async fn quote(
    tx: &mut Transaction<'_, Postgres>,
    monthly: i32,
    period: Period,
    currency: &str,
    card: bool,
) -> Result<i32, ApiResponse> {
    if !VALID_CURRENCIES.contains(&currency) || (!card && currency != "aud") {
        return Err(invalid(
            "Choose an enabled currency. Account credits are denominated in AUD.",
        ));
    }
    let rate = if currency == "aud" {
        10_000
    } else {
        sqlx::query_scalar::<_, i32>(
            "SELECT rate FROM billing_currencies WHERE code = $1 AND rate > 0 FOR SHARE",
        )
        .bind(currency)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| invalid("This currency is unavailable."))?
    };
    let aud = i64::from(monthly) * period.multiplier();
    let amount = (aud * i64::from(rate) + 5_000) / 10_000;
    if !(1..=9_999_999).contains(&amount) || !(1..=9_999_999).contains(&aud) {
        return Err(invalid("The total is outside the supported payment range."));
    }
    Ok(amount as i32)
}

pub(super) async fn start(
    tx: &mut Transaction<'_, Postgres>,
    order: Uuid,
    server: Uuid,
    user: Uuid,
    terms: Option<&Terms>,
) -> Result<(), sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO billing_services (uuid,server_uuid,root_uuid,user_uuid,starts_at,paid_until,upgrades)
         VALUES ($1,$2,$2,$3,$4,$5,$6) ON CONFLICT (uuid) DO NOTHING"
    ).bind(order).bind(server).bind(user).bind(now).bind(terms.map(|terms| terms.period.end(now)))
     .bind(Json(terms.map_or(&[] as &[BilledUpgrade], |terms| &terms.upgrades)))
     .execute(&mut **tx).await?;
    if let Some(terms) = terms {
        record_term(tx, order, order, now, terms).await?;
    }
    Ok(())
}

async fn record_term(
    tx: &mut Transaction<'_, Postgres>,
    order: Uuid,
    service: Uuid,
    start: DateTime<Utc>,
    terms: &Terms,
) -> Result<(), sqlx::Error> {
    let aud = (i64::from(terms.base_price)
        + terms
            .upgrades
            .iter()
            .map(|u| i64::from(u.price))
            .sum::<i64>())
        * terms.period.multiplier();
    sqlx::query(
        "INSERT INTO billing_paid_terms (order_uuid,service_uuid,starts_at,ends_at,aud_amount)
        VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
    )
    .bind(order)
    .bind(service)
    .bind(start)
    .bind(terms.period.end(start))
    .bind(aud as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn credit_cancellation(
    tx: &mut Transaction<'_, Postgres>,
    service: &Service,
) -> Result<(), sqlx::Error> {
    let Some(requested) = service.cancel_requested_at else {
        return Ok(());
    };
    let unused_from = requested
        .date_naive()
        .succ_opt()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .map(|time| time.and_utc())
        .unwrap_or(requested);
    let rows: Vec<(Uuid, i32)> = sqlx::query_as(
        "UPDATE billing_paid_terms
         SET closed=true, credited=FLOOR(aud_amount * GREATEST(0,EXTRACT(EPOCH FROM (ends_at-GREATEST(starts_at,$2)))) /
             NULLIF(EXTRACT(EPOCH FROM (ends_at-starts_at)),0))::integer
         WHERE service_uuid=$1 AND NOT closed AND ends_at > $2 RETURNING order_uuid,credited",
    ).bind(service.uuid).bind(unused_from).fetch_all(&mut **tx).await?;
    if rows.iter().any(|(_, amount)| *amount > 0) {
        shop::lock_balance(tx, service.user_uuid).await?;
        for (_, amount) in rows.into_iter().filter(|(_, amount)| *amount > 0) {
            sqlx::query(
                "INSERT INTO shop_credit_entries (uuid,user_uuid,amount) VALUES ($1,$2,$3)",
            )
            .bind(Uuid::new_v4())
            .bind(service.user_uuid)
            .bind(amount)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}

async fn locked_service(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user: Option<Uuid>,
) -> Result<Service, ApiResponse> {
    sqlx::query_as("SELECT * FROM billing_services WHERE uuid=$1 AND ($2::uuid IS NULL OR user_uuid=$2) FOR UPDATE")
        .bind(id).bind(user).fetch_optional(&mut **tx).await?.ok_or_else(missing)
}

async fn eligible_owner(state: &State, service: &Service, user: Uuid) -> Result<(), ApiResponse> {
    let id = service.server_uuid.ok_or_else(missing)?;
    let owner: Option<Uuid> = sqlx::query_scalar("SELECT owner_uuid FROM servers WHERE uuid=$1")
        .bind(id)
        .fetch_optional(state.database.write())
        .await?;
    if service.user_uuid != user
        || owner != Some(user)
        || service.deleting
        || service.deleted_at.is_some()
    {
        return Err(missing());
    }
    Ok(())
}

async fn pending_renewal(
    tx: &mut Transaction<'_, Postgres>,
    service: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shop_orders WHERE configuration->>'renewal'=$1
          AND (status='paid' OR (status='awaiting_payment' AND created > now()-interval '90 minutes')))"
    ).bind(service.to_string()).fetch_one(&mut **tx).await
}

async fn history(state: GetState, user: GetUser) -> ApiResponseResult {
    let pool = state.database.write();
    let orders: Vec<Order> =
        sqlx::query_as("SELECT * FROM shop_orders WHERE user_uuid=$1 ORDER BY created DESC")
            .bind(user.uuid)
            .fetch_all(pool)
            .await?;
    let domains: Vec<(String, i32, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT name,amount,currency,created FROM billing_domain_purchases WHERE user_uuid=$1 ORDER BY created DESC"
    ).bind(user.uuid).fetch_all(pool).await?;
    let credits: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(amount),0) FROM shop_credit_entries WHERE user_uuid=$1",
    )
    .bind(user.uuid)
    .fetch_one(pool)
    .await?;
    ApiResponse::new_serialized(json!({
        "orders": orders.iter().map(Order::summary).collect::<Vec<_>>(), "domains": domains, "credits": credits,
        "services": service_list(pool, Some(user.uuid)).await?, "currencies": currencies(pool).await?,
        "card_enabled": shop::stripe_key().is_some(),
    })).ok()
}

async fn service_list(pool: &PgPool, user: Option<Uuid>) -> anyhow::Result<Vec<Value>> {
    let rows: Vec<Service> = sqlx::query_as(
        "SELECT * FROM billing_services WHERE ($1::uuid IS NULL OR user_uuid=$1) ORDER BY starts_at DESC"
    ).bind(user).fetch_all(pool).await?;
    let mut list = Vec::with_capacity(rows.len());
    for service in rows {
        let order: Order = sqlx::query_as("SELECT * FROM shop_orders WHERE uuid=$1")
            .bind(service.uuid)
            .fetch_one(pool)
            .await?;
        let mut item = serde_json::to_value(&service)?;
        item["name"] = json!(order.configuration.name);
        item["product"] = json!(order.configuration.product);
        item["base_price"] = json!(
            order
                .configuration
                .terms
                .as_ref()
                .map(|terms| terms.base_price)
        );
        item["access_until"] = json!(service.access_until());
        item["next_boundary"] = json!(service.next_boundary(Utc::now()));
        item["free"] = json!(service.paid_until.is_none());
        item["is_locked"] = json!(
            service
                .access_until()
                .is_some_and(|until| until <= Utc::now())
        );
        item["cancellation_credit"] = json!(
            sqlx::query_scalar::<_, i64>(
                "SELECT COALESCE(sum(credited),0) FROM billing_paid_terms WHERE service_uuid=$1"
            )
            .bind(service.uuid)
            .fetch_one(pool)
            .await?
        );
        item["delete_after"] = if service.deleted_at.is_some() {
            json!(service.delete_after)
        } else {
            json!(
                service
                    .access_until()
                    .filter(|until| *until <= Utc::now())
                    .map(|until| until + Duration::days(30))
            )
        };
        let members = members(pool, service.root_uuid).await?;
        item["servers"] = json!(members);
        list.push(item);
    }
    Ok(list)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Change {
    Cancel,
    CancelUpgrade { upgrade: Uuid },
    UndoCancellation,
    Delete { confirmation: String },
}

async fn change(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(change): Payload<Change>,
) -> ApiResponseResult {
    shop::interactive(auth, impersonator)?;
    let mut tx = state.database.write().begin().await?;
    let mut service = locked_service(&mut tx, id, Some(user.uuid)).await?;
    eligible_owner(&state, &service, user.uuid).await?;
    if service.paid_until.is_none() && !matches!(change, Change::Delete { .. }) {
        return Err(invalid("Free servers can be removed with Delete now."));
    }
    if pending_renewal(&mut tx, id).await? {
        return Err(conflict(
            "Finish or wait for the open renewal checkout before changing this service.",
        ));
    }
    let now = Utc::now();
    match change {
        Change::Cancel => {
            if service.access_until().is_some_and(|until| until <= now) {
                return Err(conflict("The server is already locked."));
            }
            let end = service.cancel_at.or_else(|| service.next_boundary(now));
            sqlx::query(
                "UPDATE billing_services SET cancel_at=$2,cancel_requested_at=COALESCE(cancel_requested_at,now()),next_attempt=now() WHERE uuid=$1",
            )
            .bind(id)
            .bind(end)
            .execute(&mut *tx)
            .await?;
        }
        Change::CancelUpgrade { upgrade } => {
            let end = service.next_boundary(now);
            if service.access_until().is_some_and(|until| until <= now) {
                return Err(conflict("Renew the service before changing upgrades."));
            }
            let entry = service
                .upgrades
                .iter_mut()
                .find(|item| item.id == upgrade && !item.ended)
                .ok_or_else(|| invalid("This upgrade is unavailable."))?;
            entry.cancel_at = entry.cancel_at.or(end);
            sqlx::query("UPDATE billing_services SET upgrades=$2,next_attempt=now() WHERE uuid=$1")
                .bind(id)
                .bind(&service.upgrades)
                .execute(&mut *tx)
                .await?;
        }
        Change::UndoCancellation => {
            if service.access_until().is_some_and(|until| until <= now) {
                return Err(conflict(
                    "Use renewal to reopen the server during its grace period.",
                ));
            }
            sqlx::query(
                "UPDATE billing_services SET cancel_at=NULL,cancel_requested_at=NULL,next_attempt=now() WHERE uuid=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        Change::Delete { confirmation } => {
            if confirmation != "DELETE" {
                return Err(invalid("Type DELETE to permanently remove the server."));
            }
            sqlx::query(
                "UPDATE billing_services SET deleting=true,next_attempt=now() WHERE uuid=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

#[derive(Deserialize)]
struct Renewal {
    id: Uuid,
    period: Period,
    currency: String,
    amount: i32,
    payment: Payment,
}

async fn renew(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(request): Payload<Renewal>,
) -> ApiResponseResult {
    shop::interactive(auth, impersonator)?;
    let mut tx = state.database.write().begin().await?;
    let service = locked_service(&mut tx, id, Some(user.uuid)).await?;
    eligible_owner(&state, &service, user.uuid).await?;
    let until = service
        .access_until()
        .ok_or_else(|| invalid("Free servers do not need renewal."))?;
    if request.payment == Payment::Free {
        return Err(invalid("Select a payment method for renewal."));
    }
    let existing: Option<Order> =
        sqlx::query_as("SELECT * FROM shop_orders WHERE uuid=$1 AND user_uuid=$2")
            .bind(request.id)
            .bind(user.uuid)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(order) = existing {
        if order.configuration.renewal != Some(id) {
            return Err(conflict("That payment ID is already used."));
        }
        return ApiResponse::new_serialized(order.summary()).ok();
    }
    if until + Duration::days(30) <= Utc::now() {
        return Err(conflict(
            "The 30-day renewal window has ended. Contact an administrator.",
        ));
    }
    if pending_renewal(&mut tx, id).await? {
        return Err(conflict(
            "There is already a pending renewal. Continue it in payment history.",
        ));
    }
    let order: Order = sqlx::query_as("SELECT * FROM shop_orders WHERE uuid=$1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let base = order
        .configuration
        .terms
        .as_ref()
        .ok_or_else(missing)?
        .base_price;
    let upgrades: Vec<_> = service
        .upgrades
        .iter()
        .filter(|item| item.cancel_at.is_none() && !item.ended)
        .cloned()
        .collect();
    let monthly = base + upgrades.iter().map(|item| item.price).sum::<i32>();
    let card = request.payment == Payment::Card;
    let amount = quote(&mut tx, monthly, request.period, &request.currency, card).await?;
    if amount != request.amount {
        return Err(conflict(
            "Price changed. Refresh Billing and review the new total.",
        ));
    }
    let checkout = if card {
        if amount < 50 || shop::stripe_key().is_none() {
            return Err(invalid("Card checkout is unavailable for this order."));
        }
        Some(
            state
                .settings
                .get()
                .await?
                .app
                .url
                .trim_end_matches('/')
                .to_owned(),
        )
    } else {
        let balance = shop::lock_balance(&mut tx, user.uuid).await?;
        if balance < i64::from(amount) {
            return Err(invalid("There are not enough account credits."));
        }
        sqlx::query("INSERT INTO shop_credit_entries (uuid,user_uuid,amount) VALUES ($1,$2,$3)")
            .bind(request.id)
            .bind(user.uuid)
            .bind(-amount)
            .execute(&mut *tx)
            .await?;
        None
    };
    let config = order.configuration.0.renewal(
        id,
        Terms {
            period: request.period,
            currency: request.currency,
            base_price: base,
            upgrades,
        },
        checkout,
    );
    let placed: Order = sqlx::query_as(
        "INSERT INTO shop_orders (uuid,user_uuid,configuration,amount,status) VALUES ($1,$2,$3,$4,$5) RETURNING *"
    ).bind(request.id).bind(user.uuid).bind(Json(config)).bind(amount).bind(if card {"awaiting_payment"} else {"paid"})
     .fetch_one(&mut *tx).await?;
    tx.commit().await?;
    ApiResponse::new_serialized(placed.summary()).ok()
}

pub(super) async fn apply_renewal(state: &State, order: &Order) -> anyhow::Result<()> {
    let id = order
        .configuration
        .renewal
        .ok_or_else(|| anyhow::anyhow!("renewal has no service"))?;
    let terms = order
        .configuration
        .terms
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("renewal has no terms"))?;
    let mut tx = state.database.write().begin().await?;
    let service: Service =
        sqlx::query_as("SELECT * FROM billing_services WHERE uuid=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let status: String =
        sqlx::query_scalar("SELECT status FROM shop_orders WHERE uuid=$1 FOR UPDATE")
            .bind(order.uuid)
            .fetch_one(&mut *tx)
            .await?;
    if status != "paid" {
        return Ok(());
    }
    if service.deleting || service.deleted_at.is_some() || service.server_uuid.is_none() {
        shop::lock_balance(&mut tx, order.user_uuid).await?;
        // A captured card payment for a removed service is retained in history for manual refund.
        let credits = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM shop_credit_entries WHERE uuid=$1 AND amount<0)",
        )
        .bind(order.uuid)
        .fetch_one(&mut *tx)
        .await?;
        if credits {
            sqlx::query(
                "INSERT INTO shop_credit_entries (uuid,user_uuid,amount) VALUES ($1,$2,$3)",
            )
            .bind(Uuid::new_v4())
            .bind(order.user_uuid)
            .bind(order.amount)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("UPDATE shop_orders SET status=$2 WHERE uuid=$1")
            .bind(order.uuid)
            .bind(if credits { "failed" } else { "refund_required" })
            .execute(&mut *tx)
            .await?;
    } else {
        let now = Utc::now();
        let start = if service.cancel_at.is_some_and(|date| date <= now) {
            credit_cancellation(&mut tx, &service).await?;
            now
        } else {
            service
                .paid_until
                .ok_or_else(|| anyhow::anyhow!("renewal applied to a free server"))?
                .max(now)
        };
        record_term(&mut tx, order.uuid, service.uuid, start, terms).await?;
        resume(&mut tx, &service, terms.period.end(start)).await?;
        sqlx::query("UPDATE shop_orders SET status='complete',server_uuid=$2 WHERE uuid=$1")
            .bind(order.uuid)
            .bind(service.server_uuid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    invalidate(state, &service.suspended_servers).await;
    Ok(())
}

async fn resume(
    tx: &mut Transaction<'_, Postgres>,
    service: &Service,
    until: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE servers SET suspended=false WHERE uuid=ANY($1)")
        .bind(&service.suspended_servers.0)
        .execute(&mut **tx)
        .await?;
    let mut pending = service.sync_pending.0.clone();
    pending.extend_from_slice(&service.suspended_servers);
    sqlx::query(
        "UPDATE billing_services SET paid_until=$2,cancel_at=NULL,cancel_requested_at=NULL,locked_at=NULL,delete_after=NULL,
         suspended_servers='[]',sync_pending=$3,next_attempt=now() WHERE uuid=$1",
    )
    .bind(service.uuid)
    .bind(until)
    .bind(Json(pending))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn download(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    host: GetRequestHost,
    Path((id, server_id)): Path<(Uuid, Uuid)>,
) -> ApiResponseResult {
    shop::interactive(auth, impersonator)?;
    let service: Service =
        sqlx::query_as("SELECT * FROM billing_services WHERE uuid=$1 AND user_uuid=$2")
            .bind(id)
            .bind(user.uuid)
            .fetch_optional(state.database.write())
            .await?
            .ok_or_else(missing)?;
    eligible_owner(&state, &service, user.uuid).await?;
    let now = Utc::now();
    if !service
        .access_until()
        .is_some_and(|until| until <= now && now < until + Duration::days(30))
        || !members(state.database.write(), service.root_uuid)
            .await?
            .iter()
            .any(|(id, _)| *id == server_id)
    {
        return Err(conflict(
            "Billing downloads are available only during the server's 30-day grace period.",
        ));
    }
    let server = Server::by_uuid(&state.database, server_id).await?;
    if server.owner.uuid != user.uuid {
        return Err(missing());
    }
    let node = server.node.fetch_cached(&state.database).await?;
    #[derive(Serialize)]
    struct FileDownload {
        #[serde(flatten)]
        base: BasePayload,
        file_path: &'static str,
        ignored_files: Vec<String>,
        server_uuid: Uuid,
        unique_id: Uuid,
        credential: Option<Uuid>,
    }
    let token = node
        .create_jwt(
            &state.database,
            &state.jwt,
            &FileDownload {
                base: BasePayload {
                    scope: "file-download".into(),
                    issuer: "panel".into(),
                    subject: Some(user.uuid.to_compact_string()),
                    audience: vec![],
                    expiration_time: Some((now + Duration::minutes(10)).timestamp()),
                    not_before: None,
                    issued_at: Some(now.timestamp()),
                    jwt_id: Uuid::new_v4().to_compact_string(),
                },
                file_path: "/",
                ignored_files: vec![],
                server_uuid: server_id,
                unique_id: Uuid::new_v4(),
                credential: None,
            },
        )
        .await?;
    let mut url = node
        .public_url(&state, host.as_deref(), "/download/directory")
        .await?;
    url.query_pairs_mut()
        .append_pair("token", &token)
        .append_pair("archive_format", "tar_gz");
    ApiResponse::new_serialized(json!({"url":url.as_str()})).ok()
}

async fn admin_page(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    let pool = state.database.write();
    let exceptions: Vec<Order> = sqlx::query_as(
        "SELECT * FROM shop_orders WHERE status='refund_required' ORDER BY created DESC",
    )
    .fetch_all(pool)
    .await?;
    ApiResponse::new_serialized(json!({"services":service_list(pool,None).await?, "currencies":currencies(pool).await?,
        "supported":VALID_CURRENCIES, "refunds": exceptions.iter().map(Order::summary).collect::<Vec<_>>() })).ok()
}

#[derive(Deserialize)]
struct Rate {
    code: String,
    rate: i32,
}

async fn rate(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(data): Payload<Rate>,
) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    shop::interactive(auth, impersonator)?;
    if data.code == "aud"
        || !VALID_CURRENCIES.contains(&data.code.as_str())
        || !(0..=10_000_000).contains(&data.rate)
    {
        return Err(invalid(
            "Select an additional currency and enter a valid rate.",
        ));
    }
    sqlx::query("INSERT INTO billing_currencies (code,rate) VALUES ($1,$2) ON CONFLICT (code) DO UPDATE SET rate=$2")
        .bind(data.code).bind(data.rate).execute(state.database.write()).await?;
    ApiResponse::new_serialized(json!({})).ok()
}

#[derive(Deserialize)]
struct Extend {
    days: i64,
}

async fn extend(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(data): Payload<Extend>,
) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    permissions.has_admin_permission("servers.update")?;
    shop::interactive(auth, impersonator)?;
    if !(1..=3650).contains(&data.days) {
        return Err(invalid("Enter between 1 and 3,650 extra days."));
    }
    let mut tx = state.database.write().begin().await?;
    let service = locked_service(&mut tx, id, None).await?;
    if service.deleting || service.deleted_at.is_some() || service.server_uuid.is_none() {
        return Err(missing());
    }
    let paid_until = service
        .paid_until
        .ok_or_else(|| invalid("Free servers have no expiry date to extend."))?;
    let now = Utc::now();
    let base = if service.cancel_at.is_some_and(|date| date <= now) {
        credit_cancellation(&mut tx, &service).await?;
        now
    } else {
        paid_until.max(now)
    };
    resume(&mut tx, &service, base + Duration::days(data.days)).await?;
    tx.commit().await?;
    invalidate(&state, &service.suspended_servers).await;
    ApiResponse::new_serialized(json!({})).ok()
}

async fn admin_delete(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(data): Payload<Change>,
) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    permissions.has_admin_permission("servers.delete")?;
    shop::interactive(auth, impersonator)?;
    if !matches!(data,Change::Delete {confirmation} if confirmation=="DELETE") {
        return Err(invalid("Type DELETE to permanently remove the server."));
    }
    let mut tx = state.database.write().begin().await?;
    let service = locked_service(&mut tx, id, None).await?;
    if service.deleted_at.is_some() {
        return Err(missing());
    }
    if pending_renewal(&mut tx, id).await? {
        return Err(conflict(
            "Finish the pending renewal before deleting the server.",
        ));
    }
    sqlx::query("UPDATE billing_services SET deleting=true,next_attempt=now() WHERE uuid=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

pub(super) fn client_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(history))
        .route("/{id}", post(change))
        .route("/{id}/renew", post(renew))
        .route("/{id}/download/{server}", get(download))
        .with_state(state.clone())
}

pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(admin_page))
        .route("/currencies", post(rate))
        .route("/{id}/extend", post(extend))
        .route("/{id}/delete", post(admin_delete))
        .with_state(state.clone())
}

const DESCENDANTS: &str = "WITH RECURSIVE family(id, depth) AS (
    SELECT $1::uuid, 0 UNION ALL SELECT o.server_uuid, f.depth+1 FROM family f JOIN shop_orders o
    ON o.configuration->>'split_parent'=f.id::text WHERE o.server_uuid IS NOT NULL AND f.depth<64
)";

pub(super) async fn blocked(state: &State, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE ancestors(id) AS (SELECT $1::uuid UNION
         SELECT (o.configuration->>'split_parent')::uuid FROM ancestors a JOIN shop_orders o ON o.server_uuid=a.id
         WHERE o.configuration->>'split_parent' IS NOT NULL)
         SELECT EXISTS (SELECT 1 FROM billing_services b JOIN ancestors a ON a.id=b.root_uuid
         WHERE b.deleting OR b.deleted_at IS NOT NULL OR LEAST(b.paid_until,b.cancel_at)<=now())"
    ).bind(id).fetch_one(state.database.write()).await
}

async fn members(pool: &PgPool, root: Uuid) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{DESCENDANTS} SELECT s.uuid,s.name FROM family f JOIN servers s ON s.uuid=f.id ORDER BY f.depth DESC"
    ))).bind(root).fetch_all(pool).await
}

pub(super) async fn check_split(state: &State, server: Uuid) -> Result<(), ApiResponse> {
    let pool = state.database.write();
    let free: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shop_orders WHERE server_uuid=$1 AND configuration->>'free'='true')",
    ).bind(server).fetch_one(pool).await?;
    if free {
        return Err(conflict("Free servers cannot be split."));
    }
    let upgrades: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM billing_services b CROSS JOIN LATERAL jsonb_array_elements(b.upgrades) u
         WHERE b.server_uuid=$1 AND NOT (u->>'ended')::boolean
           AND (COALESCE((u->'resources'->>'memory')::bigint,0)>0
                OR COALESCE((u->'resources'->>'disk')::bigint,0)>0
                OR COALESCE((u->'resources'->>'cpu')::int,0)>0))"
    ).bind(server).fetch_one(pool).await?;
    if upgrades {
        return Err(conflict(
            "Cancel active resource upgrades before splitting the base plan.",
        ));
    }
    Ok(())
}

async fn invalidate(state: &State, ids: &[Uuid]) {
    for id in ids {
        if let Ok(server) = Server::by_uuid(&state.database, *id).await {
            invalidate_cache_keys(&state.database, &server.cache_invalidation_keys()).await;
        }
    }
}

async fn delete_servers(state: &State, service: &Service) -> anyhow::Result<()> {
    use shared::models::server_backup::ServerBackup;
    for (id, _) in members(state.database.write(), service.root_uuid).await? {
        let Some(server) = Server::by_uuid_optional(&state.database, id).await? else {
            continue;
        };
        let backups = ServerBackup::all_by_server_uuid(&state.database, id).await?;
        for backup in backups {
            backup.delete(state, Default::default()).await?;
        }
        server
            .delete(state, DeleteServerOptions { force: false })
            .await?;
    }
    sqlx::query(
        "WITH deleted AS (
            UPDATE billing_services SET deleted_at=now(),deleting=false,sync_pending='[]' WHERE uuid=$1
            RETURNING uuid, paid_until
         )
         UPDATE shop_orders SET server_uuid=NULL FROM deleted
         WHERE shop_orders.uuid=deleted.uuid AND deleted.paid_until IS NULL",
    )
    .bind(service.uuid)
    .execute(state.database.write())
    .await?;
    Ok(())
}

async fn process_service(state: &State, id: Uuid) -> anyhow::Result<()> {
    let pool = state.database.write();
    let mut tx = pool.begin().await?;
    let mut service: Service =
        sqlx::query_as("SELECT * FROM billing_services WHERE uuid=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let now = Utc::now();
    if service.deleted_at.is_some() {
        return Ok(());
    }
    let until = service.access_until();
    if until.is_some_and(|date| date <= now)
        && service.cancel_requested_at.is_some()
        && service.locked_at.is_none()
    {
        credit_cancellation(&mut tx, &service).await?;
        sqlx::query("UPDATE billing_services SET paid_until=LEAST(paid_until,$2) WHERE uuid=$1")
            .bind(id)
            .bind(until)
            .execute(&mut *tx)
            .await?;
    }
    if !service.deleting
        && (service.server_uuid.is_none()
            || (until.is_some_and(|date| date + Duration::days(30) <= now)
                && !pending_renewal(&mut tx, id).await?))
    {
        service.deleting = true;
        sqlx::query("UPDATE billing_services SET deleting=true WHERE uuid=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if service.deleting {
        tx.commit().await?;
        return delete_servers(state, &service).await;
    }
    let Some(until) = until else {
        return Ok(());
    };
    if until <= now && service.locked_at.is_none() {
        let suspended: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "{DESCENDANTS} UPDATE servers SET suspended=true WHERE uuid IN (SELECT id FROM family) AND NOT suspended RETURNING uuid"
        ))).bind(service.root_uuid).fetch_all(&mut *tx).await?;
        service.sync_pending.extend(suspended.iter().copied());
        sqlx::query("UPDATE billing_services SET locked_at=$2,delete_after=$3,suspended_servers=$4 WHERE uuid=$1")
            .bind(id).bind(until).bind(until+Duration::days(30)).bind(Json(suspended)).execute(&mut *tx).await?;
    }
    if let Some(server_id) = service.server_uuid {
        for upgrade in service
            .upgrades
            .iter_mut()
            .filter(|item| !item.ended && item.cancel_at.is_some_and(|date| date <= now))
        {
            let limit: Option<i32> = sqlx::query_scalar("UPDATE servers SET memory=GREATEST(128,memory-$2),disk=GREATEST(128,disk-$3),cpu=GREATEST(10,cpu-$4),allocation_limit=GREATEST(1,allocation_limit-$5) WHERE uuid=$1 RETURNING allocation_limit")
                .bind(server_id).bind(upgrade.resources.memory).bind(upgrade.resources.disk).bind(upgrade.resources.cpu)
                .bind(upgrade.extra_ports).fetch_optional(&mut *tx).await?;
            if let Some(limit) = limit.filter(|_| upgrade.extra_ports > 0) {
                sqlx::query(
                    "DELETE FROM server_allocations WHERE uuid IN (
                    SELECT a.uuid FROM server_allocations a JOIN servers s ON s.uuid=a.server_uuid
                    WHERE s.uuid=$1 AND a.uuid IS DISTINCT FROM s.allocation_uuid
                    ORDER BY a.created, a.uuid OFFSET $2)",
                )
                .bind(server_id)
                .bind(i64::from(limit - 1))
                .execute(&mut *tx)
                .await?;
            }
            upgrade.ended = true;
            service.sync_pending.push(server_id);
        }
    }
    service.sync_pending.sort_unstable();
    service.sync_pending.dedup();
    sqlx::query("UPDATE billing_services SET upgrades=$2,sync_pending=$3 WHERE uuid=$1")
        .bind(id)
        .bind(&service.upgrades)
        .bind(&service.sync_pending)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for server_id in service.sync_pending.iter().copied() {
        let mut tx = pool.begin().await?;
        let pending: Json<Vec<Uuid>> = sqlx::query_scalar(
            "SELECT sync_pending FROM billing_services WHERE uuid=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !pending.contains(&server_id) {
            continue;
        }
        if let Some(server) = Server::by_uuid_optional(&state.database, server_id).await? {
            invalidate_cache_keys(&state.database, &server.cache_invalidation_keys()).await;
            if server.suspended {
                let node = server.node.fetch_cached(&state.database).await?;
                let wings = node.api_client(&state.database).await?;
                let result = tokio::time::timeout(
                    std::time::Duration::from_secs(25),
                    wings.post_servers_server_power(
                        server_id,
                        &wings_api::servers_server_power::post::RequestBody {
                            action: wings_api::ServerPowerAction::Stop,
                            wait_seconds: Some(15),
                        },
                    ),
                )
                .await;
                match result {
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => {
                        tracing::warn!(server=%server_id,error=?err,"graceful billing stop was rejected")
                    }
                    Err(err) => {
                        tracing::warn!(server=%server_id,error=%err,"graceful billing stop timed out")
                    }
                }
            }
            tokio::time::timeout(std::time::Duration::from_secs(20), server.sync(state)).await??;
        }
        sqlx::query(
            "UPDATE billing_services SET sync_pending=sync_pending - $2::text WHERE uuid=$1",
        )
        .bind(id)
        .bind(server_id.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    Ok(())
}

pub(crate) async fn process_queue(state: &State) -> anyhow::Result<()> {
    for _ in 0..8 {
        let id: Option<Uuid> = sqlx::query_scalar(
            "UPDATE billing_services SET next_attempt=now()+interval '2 minutes' WHERE uuid=(
               SELECT uuid FROM billing_services WHERE deleted_at IS NULL AND next_attempt<=now() AND (
                 deleting OR server_uuid IS NULL OR jsonb_array_length(sync_pending)>0
                 OR (locked_at IS NULL AND LEAST(paid_until,cancel_at)<=now())
                 OR delete_after<=now()
                 OR EXISTS (SELECT 1 FROM jsonb_array_elements(upgrades) u
                   WHERE NOT (u->>'ended')::boolean AND (u->>'cancel_at')::timestamptz<=now()))
               ORDER BY next_attempt,uuid LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING uuid"
        ).fetch_optional(state.database.write()).await?;
        let Some(id) = id else { break };
        if let Err(err) = process_service(state, id).await {
            tracing::warn!(service=%id,error=%err,"billing work will retry");
        }
    }
    Ok(())
}
