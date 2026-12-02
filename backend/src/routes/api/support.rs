use axum::{extract::Path, http::StatusCode, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::{
    GetState, Payload, State,
    models::user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator},
    response::{ApiResponse, ApiResponseResult},
};
use sqlx::{PgPool, Postgres, Transaction};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
struct Ticket {
    uuid: Uuid,
    user_uuid: Uuid,
    subject: String,
    closed: bool,
    created: chrono::DateTime<chrono::Utc>,
    updated: chrono::DateTime<chrono::Utc>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Message {
    uuid: Uuid,
    body: String,
    staff: bool,
    created: chrono::DateTime<chrono::Utc>,
}

fn missing() -> ApiResponse {
    ApiResponse::error("Ticket unavailable.").with_status(StatusCode::NOT_FOUND)
}

fn invalid(message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(StatusCode::BAD_REQUEST)
}

async fn listing(db: &PgPool, owner: Option<Uuid>) -> ApiResponseResult {
    let tickets: Vec<Ticket> = sqlx::query_as(
        "SELECT * FROM support_tickets WHERE ($1::uuid IS NULL OR user_uuid=$1)
         ORDER BY closed, updated DESC, uuid",
    )
    .bind(owner)
    .fetch_all(db)
    .await?;
    ApiResponse::new_serialized(json!({"tickets": tickets})).ok()
}

async fn detail(db: &PgPool, owner: Option<Uuid>, id: Uuid) -> ApiResponseResult {
    let ticket: Ticket = sqlx::query_as(
        "SELECT * FROM support_tickets WHERE uuid=$1 AND ($2::uuid IS NULL OR user_uuid=$2)",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)?;
    let messages: Vec<Message> = sqlx::query_as(
        "SELECT uuid,body,staff,created FROM support_messages WHERE ticket_uuid=$1 ORDER BY created,uuid",
    ).bind(id).fetch_all(db).await?;
    ApiResponse::new_serialized(json!({"ticket":ticket,"messages":messages})).ok()
}

async fn list_owned(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    listing(state.database.write(), Some(user.uuid)).await
}

async fn read_owned(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    detail(state.database.write(), Some(user.uuid), id).await
}

async fn list_all(state: GetState, permission: GetPermissionManager) -> ApiResponseResult {
    permission.has_admin_permission("settings.update")?;
    listing(state.database.write(), None).await
}

async fn read_all(
    state: GetState,
    permission: GetPermissionManager,
    Path(id): Path<Uuid>,
) -> ApiResponseResult {
    permission.has_admin_permission("settings.update")?;
    detail(state.database.write(), None, id).await
}

#[derive(Deserialize)]
struct CreateTicket {
    subject: String,
    body: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Change {
    Reply { body: String },
    Close,
    Reopen,
}

async fn add_message(
    tx: &mut Transaction<'_, Postgres>,
    ticket: Uuid,
    body: &str,
    staff: bool,
) -> Result<(), ApiResponse> {
    let body = body.trim();
    if !(1..=4000).contains(&body.chars().count()) {
        return Err(invalid("Enter a message of 1 to 4,000 characters."));
    }
    sqlx::query("INSERT INTO support_messages (uuid,ticket_uuid,body,staff) VALUES ($1,$2,$3,$4)")
        .bind(Uuid::new_v4())
        .bind(ticket)
        .bind(body)
        .bind(staff)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn create(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(request): Payload<CreateTicket>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    let subject = request.subject.trim();
    if !(3..=120).contains(&subject.chars().count()) {
        return Err(invalid("Enter a subject of 3 to 120 characters."));
    }
    let mut tx = state.database.write().begin().await?;
    sqlx::query("SELECT uuid FROM users WHERE uuid=$1 FOR UPDATE")
        .bind(user.uuid)
        .fetch_one(&mut *tx)
        .await?;
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM support_tickets WHERE user_uuid=$1 AND NOT closed",
    )
    .bind(user.uuid)
    .fetch_one(&mut *tx)
    .await?;
    if open >= 10 {
        return Err(invalid("Close an existing ticket before opening another."));
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO support_tickets (uuid,user_uuid,subject) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(user.uuid)
        .bind(subject)
        .execute(&mut *tx)
        .await?;
    add_message(&mut tx, id, &request.body, false).await?;
    sqlx::query("INSERT INTO discord_notifications (guild_id,event,reference,channel_id)
                  SELECT guild_id,event,$1,channel_id FROM discord_channels WHERE event='ticket_create' ON CONFLICT DO NOTHING")
        .bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    ApiResponse::new_serialized(json!({"uuid":id}))
        .with_status(StatusCode::CREATED)
        .ok()
}

async fn update(db: &PgPool, id: Uuid, owner: Option<Uuid>, change: Change) -> ApiResponseResult {
    let mut tx = db.begin().await?;
    let closed: bool = sqlx::query_scalar(
        "SELECT closed FROM support_tickets WHERE uuid=$1 AND ($2::uuid IS NULL OR user_uuid=$2) FOR UPDATE",
    ).bind(id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    let closed = match change {
        Change::Reply { body } if !closed => {
            add_message(&mut tx, id, &body, owner.is_none()).await?;
            false
        }
        Change::Reply { .. } => return Err(invalid("This ticket is closed.")),
        Change::Reopen if owner.is_some() => {
            return Err(invalid("Support staff can reopen closed tickets."));
        }
        Change::Close => true,
        Change::Reopen => false,
    };
    sqlx::query("UPDATE support_tickets SET closed=$2,updated=now() WHERE uuid=$1")
        .bind(id)
        .bind(closed)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    ApiResponse::new_serialized(json!({})).ok()
}

async fn update_owned(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(change): Payload<Change>,
) -> ApiResponseResult {
    super::shop::interactive(auth, impersonator)?;
    update(state.database.write(), id, Some(user.uuid), change).await
}

async fn update_all(
    state: GetState,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
    Payload(change): Payload<Change>,
) -> ApiResponseResult {
    permission.has_admin_permission("settings.update")?;
    super::shop::interactive(auth, impersonator)?;
    update(state.database.write(), id, None, change).await
}

pub(super) fn client_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(list_owned).post(create))
        .route("/{id}", get(read_owned).post(update_owned))
        .with_state(state.clone())
}

pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(list_all))
        .route("/{id}", get(read_all).post(update_all))
        .with_state(state.clone())
}
