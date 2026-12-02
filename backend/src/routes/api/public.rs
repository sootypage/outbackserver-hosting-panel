use axum::routing::get;
use chrono::{DateTime, NaiveDate, Utc};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use serde_json::json;
use shared::{
    GetState, State,
    models::{ByUuid, node::Node},
    response::{ApiResponse, ApiResponseResult},
};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
struct Day {
    #[serde(skip)]
    node_uuid: Uuid,
    day: NaiveDate,
    online: i32,
    offline: i32,
    maintenance: i32,
}

#[derive(Serialize, sqlx::FromRow)]
struct NodeStatus {
    uuid: Uuid,
    name: String,
    region: String,
    status: String,
    checked_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    history: Vec<Day>,
}

async fn status(state: GetState) -> ApiResponseResult {
    let db = state.database.write();
    let mut nodes: Vec<NodeStatus> = sqlx::query_as(
        "SELECT n.uuid,n.name,l.name AS region,a.checked_at,
            CASE WHEN n.maintenance_enabled THEN 'maintenance'
                 WHEN a.checked_at IS NULL OR a.checked_at < now()-interval '75 seconds'
                    OR a.status='maintenance' THEN 'checking'
                 ELSE a.status END AS status
         FROM nodes n JOIN locations l ON l.uuid=n.location_uuid
         LEFT JOIN node_availability a ON a.node_uuid=n.uuid
         WHERE n.public_status_enabled ORDER BY l.name,n.name,n.uuid",
    )
    .fetch_all(db)
    .await?;
    let today = Utc::now().date_naive();
    let since = today - chrono::Days::new(29);
    let days: Vec<Day> = sqlx::query_as(
        "SELECT d.node_uuid,d.day,d.online,d.offline,d.maintenance FROM node_availability_days d
         JOIN nodes n ON n.uuid=d.node_uuid WHERE n.public_status_enabled AND d.day >= $1 ORDER BY d.day",
    ).bind(since).fetch_all(db).await?;
    let mut by_node = std::collections::HashMap::<Uuid, Vec<Day>>::new();
    for day in days {
        by_node.entry(day.node_uuid).or_default().push(day);
    }
    for node in &mut nodes {
        node.history = by_node.remove(&node.uuid).unwrap_or_default();
    }
    let service_days: Vec<(String, NaiveDate, String, DateTime<Utc>, i32, i32)> = sqlx::query_as(
        "SELECT service,day,status,checked_at,online,offline FROM service_availability_days
         WHERE day >= $1 ORDER BY day",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    let services: Vec<_> = [("panel", "Hosting panel"), ("discord", "Discord bot")].into_iter().map(|(id,name)| {
        let days: Vec<_> = service_days.iter().filter(|(service, ..)| service == id).collect();
        let latest = days.last().copied();
        let status = match id {
            "panel" => "online",
            _ if !super::discord::configured() => "unconfigured",
            _ => latest.filter(|row| row.3 > Utc::now() - chrono::Duration::seconds(75))
                .map_or("checking", |row| row.2.as_str()),
        };
        json!({"uuid":id,"name":name,"status":status,"checked_at":latest.map(|row|row.3),
            "history":days.into_iter().map(|(_,day,_,_,online,offline)|json!({"day":day,"online":online,"offline":offline,"maintenance":0})).collect::<Vec<_>>()})
    }).collect();

    ApiResponse::new_serialized(json!({"nodes":nodes,"services":services,"today":today}))
        .with_header("Cache-Control", "public, max-age=10")
        .ok()
}

pub(crate) async fn poll(state: &State) -> anyhow::Result<()> {
    let db = state.database.write();
    let slot = DateTime::<Utc>::from_timestamp(Utc::now().timestamp().div_euclid(30) * 30, 0)
        .ok_or_else(|| anyhow::anyhow!("invalid status sample time"))?;
    for (service, status) in [
        ("panel", "online"),
        ("discord", super::discord::worker_status(state).await?),
    ] {
        sqlx::query(
            "INSERT INTO service_availability_days (service,day,checked_at,status,online,offline)
            VALUES ($1,$2,$3,$4,($4='online')::integer,($4='offline')::integer)
            ON CONFLICT(service,day) DO UPDATE SET checked_at=$3,status=$4,
              online=service_availability_days.online+EXCLUDED.online,
              offline=service_availability_days.offline+EXCLUDED.offline
            WHERE service_availability_days.checked_at<$3",
        )
        .bind(service)
        .bind(slot.date_naive())
        .bind(slot)
        .bind(status)
        .execute(db)
        .await?;
    }
    let nodes: Vec<(Uuid, bool)> =
        sqlx::query_as("SELECT uuid,maintenance_enabled FROM nodes ORDER BY uuid")
            .fetch_all(db)
            .await?;
    let mut checks = stream::iter(nodes).map(|(node_uuid, paused)| async move {
        let reachable = if paused { false } else {
            let Some(node) = Node::by_uuid_optional(&state.database, node_uuid).await? else { return Ok::<(),anyhow::Error>(()) };
            node.is_reachable(&state.database).await
        };

        // Write one sample per 30-second slot. A repeat or competing worker leaves the counts unchanged.
        sqlx::query(
            "WITH sample AS (
                INSERT INTO node_availability (node_uuid,checked_at,status)
                SELECT n.uuid,$2,CASE WHEN n.maintenance_enabled OR $4 THEN 'maintenance'
                                     WHEN $3 THEN 'online' ELSE 'offline' END
                FROM nodes n WHERE n.uuid=$1
                ON CONFLICT (node_uuid) DO UPDATE SET checked_at=EXCLUDED.checked_at,status=EXCLUDED.status
                WHERE node_availability.checked_at<EXCLUDED.checked_at
                RETURNING node_uuid,checked_at,status
             )
             INSERT INTO node_availability_days (node_uuid,day,online,offline,maintenance)
             SELECT node_uuid,(checked_at AT TIME ZONE 'UTC')::date,
                    (status='online')::integer,(status='offline')::integer,(status='maintenance')::integer FROM sample
             ON CONFLICT (node_uuid,day) DO UPDATE
             SET online=node_availability_days.online+EXCLUDED.online,
                 offline=node_availability_days.offline+EXCLUDED.offline,
                 maintenance=node_availability_days.maintenance+EXCLUDED.maintenance",
        ).bind(node_uuid).bind(slot).bind(reachable).bind(paused).execute(db).await?;
        Ok(())
    }).buffer_unordered(32);
    while let Some(result) = checks.next().await {
        if let Err(err) = result {
            tracing::warn!(error=%err,"could not record node availability");
        }
    }
    if slot.timestamp().rem_euclid(3600) == 0 {
        sqlx::query("DELETE FROM node_availability_days WHERE day<$1")
            .bind(slot.date_naive() - chrono::Days::new(29))
            .execute(db)
            .await?;
        sqlx::query("DELETE FROM service_availability_days WHERE day<$1")
            .bind(slot.date_naive() - chrono::Days::new(29))
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(super) fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/status", get(status))
        .route("/catalog", get(super::shop::public_catalog))
        .with_state(state.clone())
}
