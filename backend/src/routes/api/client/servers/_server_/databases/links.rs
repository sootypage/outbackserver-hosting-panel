use axum::{extract::Path, http::StatusCode, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::{
    GetState, Payload, State,
    models::{
        ByUuid, IntoApiObject,
        server::GetServer,
        server_database::ServerDatabase,
        user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator},
    },
    response::{ApiResponse, ApiResponseResult},
};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
struct Link {
    uuid: Uuid,
    label: String,
    database_uuid: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Attachment {
    Managed { database: Uuid },
    External { label: String, url: String },
}

fn invalid(message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(StatusCode::BAD_REQUEST)
}

fn missing() -> ApiResponse {
    ApiResponse::error("Database link unavailable.").with_status(StatusCode::NOT_FOUND)
}

fn owner(server: &GetServer, user: &GetUser) -> Result<(), ApiResponse> {
    if server.owner.uuid == user.uuid {
        return Ok(());
    }
    Err(
        ApiResponse::error("Only the server owner can manage database links.")
            .with_status(StatusCode::FORBIDDEN),
    )
}

async fn list(
    state: GetState,
    server: GetServer,
    user: GetUser,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> ApiResponseResult {
    crate::routes::api::shop::interactive(auth, impersonator)?;
    permission.has_server_permission("databases.read")?;
    owner(&server, &user)?;
    let db = state.database.write();
    let links: Vec<Link> = sqlx::query_as(
        "SELECT l.uuid,l.label,l.database_uuid FROM server_database_links l
         JOIN servers destination ON destination.uuid=l.server_uuid AND destination.owner_uuid=$2
         LEFT JOIN server_databases d ON d.uuid=l.database_uuid
         LEFT JOIN servers source ON source.uuid=d.server_uuid
         WHERE l.server_uuid=$1 AND l.owner_uuid=$2 AND (l.database_uuid IS NULL OR source.owner_uuid=$2)
         ORDER BY l.label,l.uuid",
    ).bind(server.uuid).bind(user.uuid).fetch_all(db).await?;
    let available: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT d.uuid,d.name::text,s.name::text FROM server_databases d
         JOIN servers s ON s.uuid=d.server_uuid
         WHERE s.owner_uuid=$1 AND s.uuid<>$2 AND NOT EXISTS (
           SELECT 1 FROM server_database_links l WHERE l.server_uuid=$2 AND l.database_uuid=d.uuid)
         ORDER BY s.name,d.name,d.uuid",
    )
    .bind(user.uuid)
    .bind(server.uuid)
    .fetch_all(db)
    .await?;
    ApiResponse::new_serialized(json!({"links":links,"available":available})).ok()
}

async fn attach(
    state: GetState,
    server: GetServer,
    user: GetUser,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(input): Payload<Attachment>,
) -> ApiResponseResult {
    crate::routes::api::shop::interactive(auth, impersonator)?;
    permission.has_server_permission("databases.create")?;
    owner(&server, &user)?;
    let mut tx = state.database.write().begin().await?;
    sqlx::query("SELECT uuid FROM servers WHERE uuid=$1 AND owner_uuid=$2 FOR UPDATE")
        .bind(server.uuid)
        .bind(user.uuid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(missing)?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM server_database_links WHERE server_uuid=$1 AND owner_uuid=$2",
    )
    .bind(server.uuid)
    .bind(user.uuid)
    .fetch_one(&mut *tx)
    .await?;
    if count >= 20 {
        return Err(invalid("Remove a database link before adding another."));
    }
    let (label, database_uuid, external_url) = match input {
        Attachment::Managed { database } => {
            let label: String = sqlx::query_scalar(
                "SELECT d.name::text FROM server_databases d JOIN servers s ON s.uuid=d.server_uuid
                 WHERE d.uuid=$1 AND s.owner_uuid=$2 AND s.uuid<>$3",
            )
            .bind(database)
            .bind(user.uuid)
            .bind(server.uuid)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(missing)?;
            (label, Some(database), None)
        }
        Attachment::External { label, url } => {
            let label = label.trim();
            let url = url.trim();
            if !(1..=100).contains(&label.chars().count()) || url.len() > 4096 {
                return Err(invalid(
                    "Enter a label and a connection URL up to 4,096 characters.",
                ));
            }
            let parsed = reqwest::Url::parse(url)
                .map_err(|_| invalid("Enter a valid database connection URL."))?;
            if !matches!(
                parsed.scheme(),
                "postgres"
                    | "postgresql"
                    | "mysql"
                    | "mariadb"
                    | "mongodb"
                    | "mongodb+srv"
                    | "redis"
                    | "rediss"
            ) || parsed.host_str().is_none()
                || parsed.fragment().is_some()
            {
                return Err(invalid(
                    "Use a PostgreSQL, MySQL, MariaDB, MongoDB or Redis connection URL.",
                ));
            }
            // A connection URI is stored for the customer's application. The panel never dials it.
            let encrypted = state.database.encrypt(url.to_owned()).await?;
            (label.to_owned(), None, Some(encrypted))
        }
    };
    let id = Uuid::new_v4();
    let result = sqlx::query(
        "INSERT INTO server_database_links (uuid,server_uuid,owner_uuid,database_uuid,external_url,label)
         VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (server_uuid,database_uuid) DO NOTHING",
    ).bind(id).bind(server.uuid).bind(user.uuid).bind(database_uuid).bind(external_url).bind(label)
     .execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        return Err(ApiResponse::error("This database is already linked.")
            .with_status(StatusCode::CONFLICT));
    }
    tx.commit().await?;
    ApiResponse::new_serialized(json!({"uuid":id})).ok()
}

async fn details(
    state: GetState,
    server: GetServer,
    user: GetUser,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
) -> ApiResponseResult {
    crate::routes::api::shop::interactive(auth, impersonator)?;
    permission.has_server_permission("databases.read-password")?;
    owner(&server, &user)?;
    let (database, url): (Option<Uuid>, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT l.database_uuid,l.external_url FROM server_database_links l
         JOIN servers destination ON destination.uuid=l.server_uuid AND destination.owner_uuid=$3
         LEFT JOIN server_databases d ON d.uuid=l.database_uuid
         LEFT JOIN servers source ON source.uuid=d.server_uuid
         WHERE l.uuid=$1 AND l.server_uuid=$2 AND l.owner_uuid=$3
           AND (l.database_uuid IS NULL OR source.owner_uuid=$3)",
    )
    .bind(id)
    .bind(server.uuid)
    .bind(user.uuid)
    .fetch_optional(state.database.write())
    .await?
    .ok_or_else(missing)?;
    let details = if let Some(id) = database {
        let database = ServerDatabase::by_uuid(&state.database, id).await?;
        json!({"kind":"managed","database":database.into_api_object(&state, true).await?})
    } else {
        let url = state.database.decrypt(url.ok_or_else(missing)?).await?;
        json!({"kind":"external","url":url})
    };
    ApiResponse::new_serialized(details)
        .with_header("Cache-Control", "no-store")
        .ok()
}

async fn detach(
    state: GetState,
    server: GetServer,
    user: GetUser,
    permission: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Path(id): Path<Uuid>,
) -> ApiResponseResult {
    crate::routes::api::shop::interactive(auth, impersonator)?;
    permission.has_server_permission("databases.delete")?;
    owner(&server, &user)?;
    let result = sqlx::query("DELETE FROM server_database_links l USING servers s
        WHERE l.uuid=$1 AND l.server_uuid=$2 AND l.owner_uuid=$3 AND s.uuid=l.server_uuid AND s.owner_uuid=$3")
        .bind(id).bind(server.uuid).bind(user.uuid).execute(state.database.write()).await?;
    if result.rows_affected() == 0 {
        return Err(missing());
    }
    ApiResponse::new_serialized(json!({})).ok()
}

pub(super) fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(list).post(attach))
        .route("/{link}", get(details).delete(detach))
        .with_state(state.clone())
}
