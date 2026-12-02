use axum::{
    extract::Path,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::{
    GetState, Payload, State, hosting_releases,
    models::{
        ByUuid, ResolvableModel,
        database_agent_host::DatabaseAgentHost,
        node::Node,
        user::{GetAuthMethod, GetPermissionManager, GetUserImpersonator},
    },
    response::{ApiResponse, ApiResponseResult},
};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
struct Job {
    uuid: Uuid,
    target: String,
    tag: String,
    image: String,
    status: String,
    phase: Option<String>,
    created: chrono::DateTime<chrono::Utc>,
    updated: chrono::DateTime<chrono::Utc>,
}

fn error(status: StatusCode, message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(status)
}

fn component(target: &str) -> Option<&'static str> {
    if matches!(target, "panel" | "discord") {
        return Some("panel");
    }
    let (kind, id) = target.split_once(':')?;
    Uuid::parse_str(id).ok()?;
    match kind {
        "node" => Some("wings"),
        "db-agent" => Some("db-agent"),
        _ => None,
    }
}

fn parse_version(component: &str, value: &str) -> Option<semver::Version> {
    let value = value
        .strip_prefix(&format!("{component}-v"))
        .unwrap_or(value);
    value
        .trim_start_matches('v')
        .parse::<shared::updates::ParsedVersionInformation>()
        .ok()
        .map(|parsed| parsed.version)
}

fn runner_presence_key(target: &str) -> String {
    format!("hosting-release-runner:{target}")
}

async fn runner_configured(state: &State, target: &str) -> Result<bool, anyhow::Error> {
    if hosting_releases::runner_token(target).is_some() {
        return Ok(true);
    }
    if target.starts_with("node:") {
        return Ok(state
            .cache
            .get::<bool>(&runner_presence_key(target))
            .await?
            == Some(true));
    }
    Ok(false)
}

async fn report(state: &State, force: bool) -> ApiResponseResult {
    let (releases, release_error) = match hosting_releases::latest(state, force).await {
        Ok(releases) => (releases, None),
        Err(_) => {
            let message = "Could not read releases from the configured GitHub repository.";
            if force {
                return Err(error(StatusCode::BAD_GATEWAY, message));
            }
            (Default::default(), Some(message))
        }
    };
    let pool = state.database.write();
    let nodes: Vec<(Uuid, String)> = sqlx::query_as("SELECT uuid,name FROM nodes ORDER BY name")
        .fetch_all(pool)
        .await?;
    let agents: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT uuid,name FROM database_agent_hosts ORDER BY name")
            .fetch_all(pool)
            .await?;
    let jobs:Vec<Job>=sqlx::query_as("SELECT DISTINCT ON (target) uuid,target,tag,image,status,phase,created,updated FROM hosting_release_jobs ORDER BY target,created DESC")
        .fetch_all(pool).await?;
    let installed:Vec<(String,String)>=sqlx::query_as("SELECT DISTINCT ON (target) target,tag FROM hosting_release_jobs WHERE status='applied' ORDER BY target,updated DESC")
        .fetch_all(pool).await?;
    let panel_version = state.version.to_string();
    let discord_version = if super::discord::dedicated_worker() {
        super::discord::worker_version(state).await?
    } else {
        None
    };
    let services = std::iter::once(("panel".to_owned(), "Panel".to_owned()))
        .chain(
            super::discord::dedicated_worker()
                .then(|| ("discord".to_owned(), "Discord bot".to_owned())),
        )
        .chain(
            nodes
                .into_iter()
                .map(|(id, name)| (format!("node:{id}"), name)),
        )
        .chain(
            agents
                .into_iter()
                .map(|(id, name)| (format!("db-agent:{id}"), name)),
        );
    let mut targets = Vec::new();
    for (target, name) in services {
        let kind = component(&target).unwrap_or("panel");
        let deployed = installed
            .iter()
            .find_map(|(key, tag)| (key == &target).then_some(tag.as_str()));
        let current = match target.as_str() {
            "panel" => hosting_releases::build_version()
                .or(deployed)
                .or(Some(panel_version.as_str())),
            "discord" => discord_version
                .as_deref()
                .into_iter()
                .chain(deployed)
                .max_by_key(|value| parse_version(kind, value)),
            _ => deployed,
        };
        let current_version = current.and_then(|value| parse_version(kind, value));
        let update = releases.get(kind).filter(|release| {
            current_version
                .as_ref()
                .is_none_or(|version| version < &release.version)
        });
        targets.push(json!({"target":target,"name":name,"component":kind,"current":current,"release":update,
                "runner_configured":runner_configured(state, &target).await?,"job":jobs.iter().find(|job|job.target==target)}));
    }
    ApiResponse::new_serialized(
        json!({"repository":hosting_releases::repository(),"targets":targets,"release_error":release_error}),
    )
    .ok()
}

async fn list(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
    permissions.has_admin_permission("stats.read")?;
    report(&state, false).await
}

async fn recheck(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> ApiResponseResult {
    permissions.has_admin_permission("settings.update")?;
    super::shop::interactive(auth, impersonator)?;
    report(&state, true).await
}

#[derive(Deserialize)]
struct Install {
    target: String,
    tag: String,
}

async fn queue(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(data): Payload<Install>,
) -> ApiResponseResult {
    permissions.has_admin_permission("settings.update")?;
    super::shop::interactive(auth, impersonator)?;
    let invalid = || error(StatusCode::BAD_REQUEST, "Select a valid update target.");
    let kind = component(&data.target).ok_or_else(invalid)?;
    let mut current = None;
    if let Some((_, id)) = data.target.split_once(':') {
        let id = Uuid::parse_str(id).map_err(|_| invalid())?;
        if kind == "wings" {
            permissions.has_admin_permission("nodes.upgrade")?;
            let node = Node::by_uuid_optional(&state.database, id)
                .await?
                .ok_or_else(invalid)?;
            let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                Ok::<_, anyhow::Error>(
                    node.api_client(&state.database)
                        .await?
                        .get_system_overview()
                        .await?,
                )
            })
            .await;
            if let Ok(Ok(overview)) = result {
                current = parse_version(kind, &overview.version);
            }
        } else {
            permissions.has_admin_permission("database-agent-hosts.upgrade")?;
            let agent = DatabaseAgentHost::by_uuid_optional(&state.database, id)
                .await?
                .ok_or_else(invalid)?;
            let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                Ok::<_, anyhow::Error>(
                    agent
                        .api_client(&state.database)
                        .await?
                        .get_system_overview()
                        .await?,
                )
            })
            .await;
            if let Ok(Ok(overview)) = result {
                current = parse_version(kind, &overview.version);
            }
        }
    } else if data.target == "discord" {
        if !super::discord::dedicated_worker() {
            return Err(invalid());
        }
        current = super::discord::worker_version(&state)
            .await?
            .as_deref()
            .and_then(|version| parse_version(kind, version));
    } else {
        current = parse_version(kind, &state.version.to_string());
    }
    if !runner_configured(&state, &data.target).await? {
        return Err(error(
            StatusCode::CONFLICT,
            "Configure a Docker update runner for this target first.",
        ));
    }
    let releases = hosting_releases::latest(&state, false).await?;
    let release = releases
        .get(kind)
        .filter(|item| item.tag == data.tag)
        .ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "This release is no longer available. Check again.",
            )
        })?;
    let installed: Option<String> = if data.target == "panel"
        && hosting_releases::build_version().is_some()
    {
        None
    } else {
        sqlx::query_scalar(
            "SELECT tag FROM hosting_release_jobs WHERE target=$1 AND status='applied' ORDER BY updated DESC LIMIT 1",
        ).bind(&data.target).fetch_optional(state.database.write()).await?
    };
    if current
        .into_iter()
        .chain(
            installed
                .as_deref()
                .and_then(|tag| parse_version(kind, tag)),
        )
        .any(|version| version >= release.version)
    {
        return Err(error(
            StatusCode::CONFLICT,
            "The selected release is already installed or older than the installed version.",
        ));
    }
    let result = sqlx::query(
        "INSERT INTO hosting_release_jobs (uuid,target,tag,image,status)
        VALUES ($1,$2,$3,$4,'queued') ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(data.target)
    .bind(&release.tag)
    .bind(&release.image)
    .execute(state.database.write())
    .await?;
    if result.rows_affected() != 1 {
        return Err(error(
            StatusCode::CONFLICT,
            "An update is already queued for this target.",
        ));
    }
    ApiResponse::new_serialized(json!({})).ok()
}

async fn authenticate(state: &State, headers: &HeaderMap, target: &str) -> Result<(), ApiResponse> {
    let token = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if let (Some(token), Some(kind)) = (token, component(target)) {
        if hosting_releases::runner_token_matches(target, token) {
            return Ok(());
        }
        if kind == "wings"
            && token.len() == 81
            && let Some(node) = Node::resolve_cached(&state.database, token).await?
            && target == format!("node:{}", node.uuid)
        {
            return Ok(());
        }
    }
    Err(error(
        StatusCode::UNAUTHORIZED,
        "Invalid update runner credentials.",
    ))
}

async fn claim(
    state: GetState,
    Path(target): Path<String>,
    headers: HeaderMap,
) -> ApiResponseResult {
    authenticate(&state, &headers, &target).await?;
    if target.starts_with("node:") {
        state
            .cache
            .set(&runner_presence_key(&target), 120, &true)
            .await?;
    }
    let job: Option<Job> = sqlx::query_as(
        "UPDATE hosting_release_jobs SET status='running',phase=NULL,updated=now() WHERE uuid=(
         SELECT uuid FROM hosting_release_jobs WHERE target=$1 AND (status='queued'
           OR (status='running' AND updated < now()-interval '15 minutes'))
         ORDER BY created LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING uuid,target,tag,image,status,phase,created,updated",
    )
    .bind(target)
    .fetch_optional(state.database.write())
    .await?;
    ApiResponse::new_serialized(json!({"job":job})).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum UpdatePhase {
    Downloading,
    Restarting,
    Checking,
    RollingBack,
}

#[derive(Deserialize)]
struct UpdateProgress {
    phase: UpdatePhase,
}

async fn progress(
    state: GetState,
    Path((target, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
    Payload(update): Payload<UpdateProgress>,
) -> ApiResponseResult {
    authenticate(&state, &headers, &target).await?;
    let (phase, order) = match update.phase {
        UpdatePhase::Downloading => ("downloading", 1),
        UpdatePhase::Restarting => ("restarting", 2),
        UpdatePhase::Checking => ("checking", 3),
        UpdatePhase::RollingBack => ("rolling_back", 4),
    };
    sqlx::query(
        "UPDATE hosting_release_jobs SET phase=$3,updated=now()
        WHERE uuid=$1 AND target=$2 AND status='running'
          AND CASE phase WHEN 'downloading' THEN 1 WHEN 'restarting' THEN 2
                         WHEN 'checking' THEN 3 WHEN 'rolling_back' THEN 4 ELSE 0 END < $4",
    )
    .bind(id)
    .bind(target)
    .bind(phase)
    .bind(order)
    .execute(state.database.write())
    .await?;
    ApiResponse::new_serialized(json!({})).ok()
}

#[derive(Deserialize)]
struct ResultReport {
    applied: bool,
}

async fn complete(
    state: GetState,
    Path((target, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
    Payload(result): Payload<ResultReport>,
) -> ApiResponseResult {
    authenticate(&state, &headers, &target).await?;
    let status = if result.applied { "applied" } else { "failed" };
    sqlx::query("UPDATE hosting_release_jobs SET status=$3,updated=now() WHERE uuid=$1 AND target=$2 AND status='running'")
        .bind(id).bind(target).bind(status).execute(state.database.write()).await?;
    ApiResponse::new_serialized(json!({})).ok()
}

pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(list))
        .route("/check", post(recheck))
        .route("/install", post(queue))
        .with_state(state.clone())
}
pub(super) fn runner_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/{target}", post(claim))
        .route("/{target}/{id}", post(complete))
        .route("/{target}/{id}/progress", post(progress))
        .with_state(state.clone())
}
