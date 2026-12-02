use super::billing::{self, BilledUpgrade, Period, Terms};
use axum::{
    extract::Path,
    http::StatusCode,
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::{
    GetState, Payload, State,
    models::{
        ByUuid,
        location::Location,
        nest_egg::NestEgg,
        nest_egg_variable::NestEggVariable,
        node::Node,
        server::{
            AdminApiServerLimits, ApiServerFeatureLimits, CreateServerOptions, Server,
            ShopServerProvision,
        },
        user::{GetAuthMethod, GetPermissionManager, GetUser, GetUserImpersonator, User},
    },
    response::{ApiResponse, ApiResponseResult},
};
use sqlx::{PgPool, types::Json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::Duration,
};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

const MAX_PRICE: i32 = 9_999_999;
const MIN_DISK: i64 = 1024;

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Category {
    Minecraft,
    Game,
    DiscordBot,
    Website,
}

impl Category {
    fn workload(self) -> &'static str {
        match self {
            Self::Minecraft => "minecraft",
            Self::Game => "game",
            Self::DiscordBot => "discord_bot",
            Self::Website => "website",
        }
    }

    fn node_kind(self) -> &'static str {
        match self {
            Self::Minecraft | Self::Game => "game_servers",
            Self::DiscordBot | Self::Website => "website_bots",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) struct Resources {
    pub(super) memory: i64,
    pub(super) disk: i64,
    pub(super) cpu: i32,
}

impl Resources {
    fn sane(self, minimum: Self) -> bool {
        (minimum.memory..=1_048_576).contains(&self.memory)
            && (minimum.disk..=16_777_216).contains(&self.disk)
            && (minimum.cpu..=10_000).contains(&self.cpu)
    }

    fn add(self, other: Self) -> Self {
        Self {
            memory: self.memory + other.memory,
            disk: self.disk + other.disk,
            cpu: self.cpu + other.cpu,
        }
    }

    fn limits(self) -> AdminApiServerLimits {
        AdminApiServerLimits {
            cpu: self.cpu,
            memory: self.memory,
            memory_overhead: 0,
            swap: 0,
            disk: self.disk,
            io_weight: None,
            bandwidth: None,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Plan {
    id: Uuid,
    name: String,
    price: i32,
    resources: Resources,
    snapshots: i32,
    #[serde(default)]
    databases: i32,
}

#[derive(Clone, Deserialize, Serialize)]
struct Upgrade {
    id: Uuid,
    name: String,
    price: i32,
    resources: Resources,
    #[serde(default)]
    extra_ports: i32,
}

#[derive(Clone, Deserialize, Serialize)]
struct Runtime {
    id: Uuid,
    name: String,
    egg: Uuid,
    image: String,
    startup: String,
    versions: Vec<String>,
    version_variable: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Product {
    name: String,
    description: String,
    category: Category,
    active: bool,
    #[serde(default)]
    free: bool,
    plans: Vec<Plan>,
    upgrades: Vec<Upgrade>,
    runtimes: Vec<Runtime>,
    regions: Vec<Uuid>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Configuration {
    pub(super) name: String,
    pub(super) product: String,
    #[serde(default)]
    requires_hostname: bool,
    #[serde(default)]
    free: bool,
    category: Category,
    egg: Uuid,
    image: String,
    startup: String,
    #[serde(default)]
    variables: HashMap<Uuid, String>,
    region: Uuid,
    resources: Resources,
    snapshots: i32,
    #[serde(default)]
    databases: i32,
    #[serde(default)]
    extra_ports: i32,
    #[serde(default)]
    split_parent: Option<Uuid>,
    #[serde(default)]
    split_uses_spare: bool,
    #[serde(default)]
    checkout_base: Option<String>,
    #[serde(default)]
    node: Option<Uuid>,
    #[serde(default)]
    allocation: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) terms: Option<Terms>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) renewal: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Order {
    pub(super) uuid: Uuid,
    pub(super) user_uuid: Uuid,
    pub(super) configuration: Json<Configuration>,
    pub(super) amount: i32,
    pub(super) status: String,
    stripe_session: Option<String>,
    checkout_url: Option<String>,
    server_uuid: Option<Uuid>,
    created: chrono::DateTime<chrono::Utc>,
}

impl Order {
    pub(super) fn summary(&self) -> serde_json::Value {
        json!({
            "id": self.uuid, "name": self.configuration.name, "product": self.configuration.product,
            "amount": self.amount, "status": self.status, "created": self.created, "free": self.configuration.free,
            "currency": self.configuration.currency(), "period": self.configuration.terms.as_ref().map(|t| t.period),
            "upgrades": self.configuration.terms.as_ref().map(|terms| terms.upgrades.iter().map(|upgrade| &upgrade.name).collect::<Vec<_>>()),
            "server": (self.status == "complete").then_some(self.server_uuid).flatten(),
            "checkout_url": (self.status == "awaiting_payment").then_some(self.checkout_url.as_deref()).flatten(),
        })
    }
}

impl Configuration {
    fn currency(&self) -> &str {
        if self.free {
            return "aud";
        }
        self.terms
            .as_ref()
            .map(|t| t.currency.as_str())
            .unwrap_or("usd")
    }

    pub(super) fn renewal(
        mut self,
        service: Uuid,
        terms: Terms,
        checkout_base: Option<String>,
    ) -> Self {
        self.product = format!("{} renewal", self.product);
        self.renewal = Some(service);
        self.terms = Some(terms);
        self.checkout_base = checkout_base;
        self.variables.clear();
        self.node = None;
        self.allocation = None;
        self
    }
}

fn error(status: StatusCode, message: &str) -> ApiResponse {
    ApiResponse::error(message).with_status(status)
}

fn invalid(message: &str) -> ApiResponse {
    error(StatusCode::BAD_REQUEST, message)
}

fn name_ok(name: &str) -> bool {
    (3..=100).contains(&name.trim().chars().count()) && !name.chars().any(char::is_control)
}

pub(super) fn interactive(
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> Result<(), ApiResponse> {
    if auth.api_key_uuid().is_some() || impersonator.0.is_some() {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Use your own signed-in session.",
        ));
    }
    Ok(())
}

async fn products(pool: &PgPool) -> Result<Vec<(Uuid, Json<Product>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT uuid, configuration FROM shop_products ORDER BY configuration->>'name', uuid",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn public_catalog(state: GetState) -> ApiResponseResult {
    let entries = products(state.database.read()).await?.into_iter()
        .filter(|(_, product)| product.active && !product.plans.is_empty())
        .map(|(id, product)| json!({
            "id":id, "name":product.name, "description":product.description, "category":product.category,
            "starting_price": product.plans.iter().map(|plan|plan.price).min(), "free": product.free,
        })).collect::<Vec<_>>();
    ApiResponse::new_serialized(json!({"products":entries}))
        .with_header("Cache-Control", "public, max-age=30")
        .ok()
}

async fn regions(pool: &PgPool) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as("SELECT uuid, name::text FROM locations ORDER BY name")
        .fetch_all(pool)
        .await
}

async fn catalog(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
) -> ApiResponseResult {
    interactive(auth, impersonator)?;
    let pool = state.database.write();
    let active_regions: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT DISTINCT n.location_uuid, n.hosting_kind FROM nodes n
         WHERE n.deployment_enabled AND NOT n.maintenance_enabled AND n.hosting_kind <> 'databases'
           AND EXISTS (SELECT 1 FROM node_availability a WHERE a.node_uuid=n.uuid
                       AND a.status='online' AND a.checked_at >= now()-interval '75 seconds')
           AND EXISTS (SELECT 1 FROM node_allocations a WHERE a.node_uuid = n.uuid)",
    )
    .fetch_all(pool)
    .await?;
    let items = products(pool).await?.into_iter().filter(|(_, item)| item.active).map(|(id, item)| {
        let runtimes: Vec<_> = item.runtimes.iter().map(|runtime| json!({
            "id": runtime.id, "name": runtime.name, "versions": runtime.versions,
        })).collect();
        let available_regions: Vec<_> = item.regions.iter().filter(|region| {
            active_regions.iter().any(|(active, kind)| active == *region
                && (kind == "everything" || kind == item.category.node_kind()))
        }).collect();
        let upgrades = if item.free { &[][..] } else { item.upgrades.as_slice() };
        json!({
            "id": id, "name": item.name, "description": item.description, "category": item.category, "free": item.free,
            "plans": item.plans, "upgrades": upgrades, "runtimes": runtimes, "regions": available_regions,
        })
    }).collect::<Vec<_>>();
    let orders: Vec<Order> = sqlx::query_as(
        "SELECT * FROM shop_orders WHERE user_uuid = $1 ORDER BY created DESC LIMIT 50",
    )
    .bind(user.uuid)
    .fetch_all(pool)
    .await?;
    let credits: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(amount), 0) FROM shop_credit_entries WHERE user_uuid = $1",
    )
    .bind(user.uuid)
    .fetch_one(pool)
    .await?;
    ApiResponse::new_serialized(json!({
        "products": items, "regions": regions(pool).await?, "credits": credits,
        "card_enabled": stripe_key().is_some(), "orders": orders.iter().map(Order::summary).collect::<Vec<_>>(),
        "currencies": billing::currencies(pool).await?, "free_server_claimed": free_server_claimed(pool, user.uuid).await?,
        "free_subdomains": super::dns::free_offers(pool).await?,
    })).ok()
}

async fn admin_catalog(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    let pool = state.database.write();
    let eggs: Vec<(Uuid, String, serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT uuid, name::text, docker_images::jsonb, startup_commands::jsonb FROM nest_eggs ORDER BY name",
    ).fetch_all(pool).await?;
    let orders: Vec<Order> =
        sqlx::query_as("SELECT * FROM shop_orders ORDER BY created DESC LIMIT 100")
            .fetch_all(pool)
            .await?;
    ApiResponse::new_serialized(json!({
        "products": products(pool).await?, "regions": regions(pool).await?, "eggs": eggs,
        "orders": orders.iter().map(|order| {
            let mut summary = order.summary();
            summary["user"] = json!(order.user_uuid);
            summary["checkout_url"] = serde_json::Value::Null;
            summary
        }).collect::<Vec<_>>(),
    }))
    .ok()
}

async fn save_product(
    state: GetState,
    permissions: GetPermissionManager,
    Path(id): Path<Uuid>,
    Payload(product): Payload<Product>,
) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    if !name_ok(&product.name)
        || product.description.chars().count() > 1000
        || !(1..=30).contains(&product.plans.len())
        || product.upgrades.len() > 30
        || !(1..=30).contains(&product.runtimes.len())
        || !(1..=50).contains(&product.regions.len())
    {
        return Err(invalid(
            "Provide a name, at least one plan, runtime and region, and a description under 1,000 characters.",
        ));
    }
    let minimum = Resources {
        memory: 128,
        disk: 128,
        cpu: 10,
    };
    let zero = Resources {
        memory: 0,
        disk: 0,
        cpu: 0,
    };
    let mut ids = HashSet::new();
    for plan in &product.plans {
        if !ids.insert(plan.id)
            || !name_ok(&plan.name)
            || if product.free {
                plan.price != 0
            } else {
                !(1..=MAX_PRICE).contains(&plan.price)
            }
            || !plan.resources.sane(minimum)
            || !(0..=100).contains(&plan.snapshots)
            || !(0..=100).contains(&plan.databases)
        {
            return Err(invalid(
                "A plan has an invalid name, price, resource limit or snapshot limit.",
            ));
        }
    }
    for upgrade in &product.upgrades {
        if !ids.insert(upgrade.id)
            || !name_ok(&upgrade.name)
            || !(0..=MAX_PRICE).contains(&upgrade.price)
            || !(0..=20).contains(&upgrade.extra_ports)
            || !upgrade.resources.sane(zero)
        {
            return Err(invalid(
                "An upgrade has an invalid name, price or resource limit.",
            ));
        }
    }
    for region in &product.regions {
        if Location::by_uuid_optional(&state.database, *region)
            .await?
            .is_none()
        {
            return Err(invalid("A selected region does not exist."));
        }
    }
    for runtime in &product.runtimes {
        if !ids.insert(runtime.id)
            || !name_ok(&runtime.name)
            || runtime.versions.len() > 120
            || runtime.versions.iter().any(|version| {
                version.is_empty()
                    || version.len() > 64
                    || !version
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b".-_+".contains(&c))
            })
            || (runtime.versions.is_empty() != runtime.version_variable.is_none())
            || (product.category == Category::Minecraft && runtime.versions.is_empty())
        {
            return Err(invalid(
                "Supply a valid runtime. Minecraft runtimes require explicit versions and an egg version variable.",
            ));
        }
        let egg = NestEgg::by_uuid_optional(&state.database, runtime.egg)
            .await?
            .ok_or_else(|| invalid("A selected egg does not exist."))?;
        if !egg
            .docker_images
            .values()
            .any(|item| item.as_str() == runtime.image)
            || !egg
                .startup_commands
                .values()
                .any(|item| item.as_str() == runtime.startup)
        {
            return Err(invalid(
                "Select a Docker image and startup command configured on the egg.",
            ));
        }
        for version in &runtime.versions {
            resolve_variables(
                &state,
                runtime.egg,
                runtime
                    .version_variable
                    .as_deref()
                    .zip(Some(version.as_str())),
            )
            .await?;
        }
        if runtime.versions.is_empty() {
            resolve_variables(&state, runtime.egg, None).await?;
        }
    }
    sqlx::query(
        "INSERT INTO shop_products (uuid, configuration) VALUES ($1, $2)
        ON CONFLICT (uuid) DO UPDATE SET configuration = EXCLUDED.configuration",
    )
    .bind(id)
    .bind(Json(product))
    .execute(state.database.write())
    .await?;
    ApiResponse::new_serialized(json!({ "id": id })).ok()
}

#[derive(Deserialize)]
struct CreditChange {
    id: Uuid,
    user: Uuid,
    amount: i32,
}

async fn change_credit(
    state: GetState,
    permissions: GetPermissionManager,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    activity: shared::models::admin_activity::GetAdminActivityLogger,
    Payload(change): Payload<CreditChange>,
) -> ApiResponseResult {
    permissions.has_admin_permission("shop.manage")?;
    interactive(auth, impersonator)?;
    if change.amount == 0
        || !(-MAX_PRICE..=MAX_PRICE).contains(&change.amount)
        || User::by_uuid_optional(&state.database, change.user)
            .await?
            .is_none()
    {
        return Err(invalid("Enter a valid user UUID and an amount in cents."));
    }
    let mut tx = state.database.write().begin().await?;
    let balance = lock_balance(&mut tx, change.user).await?;
    let existing: Option<(Uuid, i32)> =
        sqlx::query_as("SELECT user_uuid, amount FROM shop_credit_entries WHERE uuid = $1")
            .bind(change.id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(existing) = existing {
        if existing != (change.user, change.amount) {
            return Err(invalid("This credit adjustment was already used."));
        }
        return ApiResponse::new_serialized(json!({ "credits": balance })).ok();
    }
    let updated = balance + i64::from(change.amount);
    if updated < 0 {
        return Err(invalid("The adjustment would make the balance negative."));
    }
    sqlx::query("INSERT INTO shop_credit_entries (uuid, user_uuid, amount) VALUES ($1, $2, $3)")
        .bind(change.id)
        .bind(change.user)
        .bind(change.amount)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    activity
        .log(
            "shop:credits:adjust",
            json!({ "id": change.id, "user_uuid": change.user, "amount": change.amount }),
        )
        .await;
    ApiResponse::new_serialized(json!({ "credits": updated })).ok()
}

pub(super) async fn lock_balance(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 72491))")
        .bind(user.to_string())
        .execute(&mut **tx)
        .await?;
    sqlx::query_scalar(
        "SELECT COALESCE(sum(amount), 0) FROM shop_credit_entries WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&mut **tx)
    .await
}

async fn resolve_variables(
    state: &State,
    egg: Uuid,
    version: Option<(&str, &str)>,
) -> Result<HashMap<Uuid, String>, ApiResponse> {
    let variables = NestEggVariable::all_by_egg_uuid(&state.database, egg).await?;
    if version.is_some_and(|(key, _)| {
        !variables
            .iter()
            .any(|variable| variable.env_variable.as_str() == key)
    }) {
        return Err(invalid("The version variable does not exist on the egg."));
    }
    let values: HashMap<_, _> = variables
        .iter()
        .map(|variable| {
            let value = version
                .filter(|(key, _)| *key == variable.env_variable.as_str())
                .map(|(_, value)| value)
                .unwrap_or_else(|| variable.default_value.as_deref().unwrap_or(""));
            (
                variable.env_variable.as_str(),
                (variable.rules.as_slice(), value),
            )
        })
        .collect();
    let validator =
        rule_validator::Validator::new(values.clone()).map_err(|err| invalid(&err.to_string()))?;
    validator
        .validate()
        .map_err(|err| invalid(&err.to_string()))?;
    Ok(variables
        .iter()
        .filter(|variable| !validator.is_excluded(&variable.env_variable))
        .map(|variable| {
            (
                variable.uuid,
                values[variable.env_variable.as_str()].1.to_owned(),
            )
        })
        .collect())
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Payment {
    Card,
    Credits,
    Free,
}

async fn free_server_claimed(
    db: impl sqlx::PgExecutor<'_>,
    user: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM shop_orders o LEFT JOIN servers s ON s.uuid = o.server_uuid
           WHERE o.configuration->>'free' = 'true' AND (
             (o.user_uuid = $1 AND o.status IN ('paid', 'launching'))
             OR (o.status = 'complete' AND (o.user_uuid = $1 OR s.owner_uuid = $1) AND s.uuid IS NOT NULL)
           )
         )",
    )
    .bind(user)
    .fetch_one(db)
    .await
}

#[derive(Deserialize)]
struct Purchase {
    id: Uuid,
    product: Uuid,
    plan: Uuid,
    runtime: Uuid,
    version: Option<String>,
    region: Uuid,
    upgrades: Vec<Uuid>,
    name: String,
    expected_amount: i32,
    payment: Payment,
    subdomain: Option<super::dns::FreeSubdomain>,
    #[serde(default)]
    period: Period,
    #[serde(default = "billing::aud")]
    currency: String,
}

async fn purchase(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    Payload(request): Payload<Purchase>,
) -> ApiResponseResult {
    interactive(auth, impersonator)?;
    let pool = state.database.write();
    let mut tx = pool.begin().await?;
    let balance = lock_balance(&mut tx, user.uuid).await?;
    let existing: Option<Order> =
        sqlx::query_as("SELECT * FROM shop_orders WHERE uuid = $1 AND user_uuid = $2")
            .bind(request.id)
            .bind(user.uuid)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(order) = existing {
        tx.commit().await?;
        return ApiResponse::new_serialized(order.summary()).ok();
    }
    if !name_ok(&request.name) || request.upgrades.len() > 30 {
        return Err(invalid("Enter a server name with 3 to 100 characters."));
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM shop_orders WHERE user_uuid = $1 AND status IN ('awaiting_payment','paid','launching')",
    ).bind(user.uuid).fetch_one(&mut *tx).await?;
    if pending >= 8 {
        return Err(invalid("Complete an existing order before adding another."));
    }

    let product: Json<Product> =
        sqlx::query_scalar("SELECT configuration FROM shop_products WHERE uuid = $1")
            .bind(request.product)
            .fetch_optional(&mut *tx)
            .await?
            .filter(|product: &Json<Product>| product.active)
            .ok_or_else(|| invalid("This product is unavailable."))?;
    let plan = product
        .plans
        .iter()
        .find(|plan| plan.id == request.plan)
        .ok_or_else(|| invalid("This plan is unavailable."))?;
    if product.free {
        if request.payment != Payment::Free || !request.upgrades.is_empty() {
            return Err(invalid(
                "Claim the free plan without upgrades or a payment method.",
            ));
        }
        if free_server_claimed(&mut *tx, user.uuid).await? {
            return Err(error(
                StatusCode::CONFLICT,
                "This account already has a free server or a claim in progress.",
            ));
        }
    } else if request.payment == Payment::Free {
        return Err(invalid("Select a payment method for this plan."));
    }
    if request.subdomain.is_some() && !product.free {
        return Err(invalid(
            "Choose a subdomain from the server's Subdomains tab after purchase.",
        ));
    }
    let runtime = product
        .runtimes
        .iter()
        .find(|runtime| runtime.id == request.runtime)
        .ok_or_else(|| invalid("This runtime is unavailable."))?;
    if !product.regions.contains(&request.region) {
        return Err(invalid("This region is unavailable."));
    }
    let version = match &request.version {
        Some(version) if runtime.versions.contains(version) => Some(version.as_str()),
        None if runtime.versions.is_empty() => None,
        _ => return Err(invalid("Select a supported version.")),
    };
    let mut resources = plan.resources;
    let mut monthly = plan.price;
    let mut billed_upgrades = Vec::new();
    let mut extra_ports = 0;
    let mut selected = HashSet::new();
    for upgrade_id in &request.upgrades {
        let upgrade = product
            .upgrades
            .iter()
            .find(|upgrade| upgrade.id == *upgrade_id && selected.insert(upgrade.id))
            .ok_or_else(|| invalid("An upgrade is unavailable or selected more than once."))?;
        monthly += upgrade.price;
        extra_ports += upgrade.extra_ports;
        billed_upgrades.push(BilledUpgrade {
            id: upgrade.id,
            name: upgrade.name.clone(),
            price: upgrade.price,
            resources: upgrade.resources,
            extra_ports: upgrade.extra_ports,
            cancel_at: None,
            ended: false,
        });
        resources = resources.add(upgrade.resources);
    }
    let card = request.payment == Payment::Card;
    let amount = if product.free {
        0
    } else {
        billing::quote(&mut tx, monthly, request.period, &request.currency, card).await?
    };
    if amount != request.expected_amount {
        return Err(error(
            StatusCode::CONFLICT,
            "The price changed. Refresh the shop and review the new total.",
        ));
    }
    if amount > MAX_PRICE
        || extra_ports > 20
        || !resources.sane(Resources {
            memory: 128,
            disk: 128,
            cpu: 10,
        })
    {
        return Err(invalid("The selected upgrades exceed the order limits."));
    }
    if card && (amount < 50 || stripe_key().is_none()) {
        return Err(invalid("Card checkout is unavailable for this order."));
    }
    if request.payment == Payment::Credits && balance < i64::from(amount) {
        return Err(invalid(
            "A paid plan and sufficient account credits are required.",
        ));
    }
    let mut configuration = Configuration {
        name: request.name.trim().to_owned(),
        product: product.name.clone(),
        free: product.free,
        requires_hostname: request.subdomain.is_some(),
        category: product.category,
        egg: runtime.egg,
        image: runtime.image.clone(),
        startup: runtime.startup.clone(),
        variables: resolve_variables(
            &state,
            runtime.egg,
            runtime.version_variable.as_deref().zip(version),
        )
        .await?,
        region: request.region,
        resources,
        snapshots: plan.snapshots,
        databases: plan.databases,
        extra_ports,
        split_parent: None,
        split_uses_spare: false,
        checkout_base: if card {
            let settings = state.settings.get().await?;
            Some(settings.app.url.trim_end_matches('/').to_owned())
        } else {
            None
        },
        node: None,
        allocation: None,
        terms: (!product.free).then_some(Terms {
            period: request.period,
            currency: request.currency,
            base_price: plan.price,
            upgrades: billed_upgrades,
        }),
        renewal: None,
    };
    lock_capacity(&mut tx).await?;
    let (node, allocation) = candidate(&state, &configuration, None)
        .await?
        .ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "This region has no available hosting capacity.",
            )
        })?;
    configuration.node = Some(node);
    configuration.allocation = Some(allocation);
    let status = if card { "awaiting_payment" } else { "paid" };
    let order: Order = sqlx::query_as(
        "INSERT INTO shop_orders (uuid, user_uuid, configuration, amount, status)
         VALUES ($1,$2,$3,$4,$5) RETURNING *",
    )
    .bind(request.id)
    .bind(user.uuid)
    .bind(Json(configuration))
    .bind(amount)
    .bind(status)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(subdomain) = request.subdomain {
        super::dns::reserve_free_subdomain(&mut tx, order.uuid, user.uuid, subdomain).await?;
    }
    if request.payment == Payment::Credits {
        sqlx::query("INSERT INTO shop_credit_entries (uuid, user_uuid, amount) VALUES ($1,$2,$3)")
            .bind(order.uuid)
            .bind(user.uuid)
            .bind(-amount)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    ApiResponse::new_serialized(order.summary()).ok()
}

pub(super) fn client_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(catalog))
        .route("/orders", post(purchase))
        .with_state(state.clone())
}

pub(super) fn admin_router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .route("/", get(admin_catalog))
        .route("/products/{id}", put(save_product))
        .route("/credits", post(change_credit))
        .with_state(state.clone())
}

pub(super) fn stripe_key() -> Option<&'static str> {
    static KEY: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var("SHOP_STRIPE_SECRET_KEY")
            .ok()
            .filter(|key| !key.is_empty())
    });
    KEY.as_deref()
}

#[derive(Deserialize)]
struct StripeSession {
    id: String,
    url: Option<String>,
    status: String,
    payment_status: String,
    currency: Option<String>,
    amount_total: Option<i32>,
    client_reference_id: Option<String>,
}

async fn check_card(state: &State, order: &Order) -> anyhow::Result<()> {
    if order.stripe_session.is_none()
        && chrono::Utc::now() - order.created >= chrono::Duration::minutes(10)
    {
        sqlx::query(
            "UPDATE shop_orders SET status = 'expired', configuration = configuration - 'variables'
            WHERE uuid = $1 AND status = 'awaiting_payment' AND stripe_session IS NULL",
        )
        .bind(order.uuid)
        .execute(state.database.write())
        .await?;
        return Ok(());
    }
    let key = stripe_key().ok_or_else(|| anyhow::anyhow!("Stripe key is missing"))?;
    let reference = order.uuid.to_string();
    let response = if let Some(session) = &order.stripe_session {
        state.client.get(format!(
            "https://api.stripe.com/v1/checkout/sessions/{session}"
        ))
    } else {
        let base = order
            .configuration
            .checkout_base
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("checkout base URL is missing"))?;
        let return_page = if order.configuration.renewal.is_some() {
            "billing"
        } else {
            "shop"
        };
        let return_url = format!("{base}/{return_page}?order={reference}");
        let expires_at = (order.created + chrono::Duration::minutes(45))
            .timestamp()
            .to_string();
        state
            .client
            .post("https://api.stripe.com/v1/checkout/sessions")
            .header("Idempotency-Key", format!("calagopus-shop-{reference}"))
            .form(&[
                ("mode", "payment"),
                ("expires_at", expires_at.as_str()),
                ("payment_method_types[0]", "card"),
                ("client_reference_id", reference.as_str()),
                ("success_url", return_url.as_str()),
                ("cancel_url", return_url.as_str()),
                ("line_items[0][quantity]", "1"),
                (
                    "line_items[0][price_data][currency]",
                    order.configuration.currency(),
                ),
                (
                    "line_items[0][price_data][unit_amount]",
                    &order.amount.to_string(),
                ),
                (
                    "line_items[0][price_data][product_data][name]",
                    &order.configuration.product,
                ),
            ])
    }
    .bearer_auth(key)
    .timeout(Duration::from_secs(15))
    .send()
    .await?
    .error_for_status()?;
    let session = response.json::<StripeSession>().await?;
    anyhow::ensure!(
        session.client_reference_id.as_deref() == Some(reference.as_str())
            && session.amount_total == Some(order.amount)
            && session.currency.as_deref() == Some(order.configuration.currency())
            && order
                .stripe_session
                .as_ref()
                .is_none_or(|id| id == &session.id),
        "Stripe session did not match order"
    );
    let status = match (session.status.as_str(), session.payment_status.as_str()) {
        ("complete", "paid") => "paid",
        ("expired", _) => "expired",
        _ => "awaiting_payment",
    };
    sqlx::query(
        "UPDATE shop_orders SET status = $2, stripe_session = $3, checkout_url = $4,
        next_attempt = CASE WHEN $2 = 'paid' THEN now() ELSE now() + interval '40 seconds' END
        WHERE uuid = $1 AND status = 'awaiting_payment'",
    )
    .bind(order.uuid)
    .bind(status)
    .bind(session.id)
    .bind(session.url)
    .execute(state.database.write())
    .await?;
    Ok(())
}

async fn candidate(
    state: &State,
    config: &Configuration,
    order_id: Option<Uuid>,
) -> Result<Option<(Uuid, Uuid)>, shared::database::DatabaseError> {
    let nodes: Vec<Uuid> = if let Some(parent) = config.split_parent {
        sqlx::query_scalar("SELECT node_uuid FROM servers WHERE uuid = $1")
            .bind(parent)
            .fetch_all(state.database.write())
            .await?
    } else {
        Node::by_location_uuids_most_eligible(
            &state.database,
            &[config.region],
            config.resources.limits(),
            false,
            1.0,
            0.0,
        )
        .await?
        .into_iter()
        .map(|node| node.uuid)
        .collect()
    };
    for node in nodes {
        let match_allocation = sqlx::query_scalar::<_, Uuid>(
            "SELECT a.uuid FROM node_allocations a JOIN nodes n ON n.uuid = a.node_uuid
             WHERE a.node_uuid = $1 AND NOT n.maintenance_enabled
               AND (NOT $9 OR n.server_hostname IS NOT NULL)
               AND EXISTS (SELECT 1 FROM node_availability h WHERE h.node_uuid=n.uuid
                           AND h.status='online' AND h.checked_at >= now()-interval '75 seconds')
               AND n.hosting_kind IN ('everything', $7)
               AND ($3 OR n.deployment_enabled)
               AND (($8::uuid IS NULL AND NOT EXISTS (SELECT 1 FROM server_allocations s WHERE s.allocation_uuid = a.uuid))
                 OR ($8 IS NOT NULL AND a.uuid = $6 AND EXISTS (
                   SELECT 1 FROM server_allocations s JOIN servers p ON p.uuid = s.server_uuid
                   WHERE p.uuid=$8 AND s.allocation_uuid=a.uuid AND s.uuid IS DISTINCT FROM p.allocation_uuid)))
               AND NOT EXISTS (SELECT 1 FROM shop_orders o WHERE o.status IN ('awaiting_payment', 'paid')
                 AND o.uuid IS DISTINCT FROM $2 AND o.configuration->>'allocation' = a.uuid::text)
               AND (
                 (n.memory = 0 OR n.memory >= $4
                     + COALESCE((SELECT sum(memory + memory_overhead) FROM servers WHERE node_uuid = n.uuid), 0)
                     + COALESCE((SELECT sum((o.configuration->'resources'->>'memory')::bigint) FROM shop_orders o
                         WHERE o.status IN ('awaiting_payment', 'paid') AND o.uuid IS DISTINCT FROM $2
                           AND o.configuration->>'node' = n.uuid::text AND o.configuration->>'split_parent' IS NULL), 0))
                 AND (n.disk = 0 OR n.disk >= $5
                     + COALESCE((SELECT sum(disk) FROM servers WHERE node_uuid = n.uuid), 0)
                     + COALESCE((SELECT sum((o.configuration->'resources'->>'disk')::bigint) FROM shop_orders o
                         WHERE o.status IN ('awaiting_payment', 'paid') AND o.uuid IS DISTINCT FROM $2
                           AND o.configuration->>'node' = n.uuid::text AND o.configuration->>'split_parent' IS NULL), 0))
               )
             ORDER BY (a.uuid = $6) DESC NULLS LAST, a.port, a.uuid LIMIT 1",
        ).bind(node).bind(order_id).bind(config.split_parent.is_some())
            .bind(if config.split_parent.is_some() { 0 } else { config.resources.memory })
            .bind(if config.split_parent.is_some() { 0 } else { config.resources.disk })
            .bind(config.allocation)
            .bind(config.category.node_kind())
            .bind(config.split_parent.filter(|_| config.split_uses_spare))
            .bind(config.requires_hostname)
            .fetch_optional(state.database.write()).await?;
        if let Some(allocation) = match_allocation
            && let Some(candidate) = Node::by_uuid_optional(&state.database, node).await?
            && candidate.is_reachable(&state.database).await
        {
            return Ok(Some((node, allocation)));
        }
    }
    Ok(None)
}

async fn provision(state: &State, order: &Order) -> anyhow::Result<()> {
    let config = &order.configuration;
    let mut lock = state.database.write().begin().await?;
    lock_capacity(&mut lock).await?;
    if config.split_uses_spare {
        let still_spare: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM server_allocations a JOIN servers s ON s.uuid=a.server_uuid
             WHERE s.uuid=$1 AND a.allocation_uuid=$2 AND a.uuid IS DISTINCT FROM s.allocation_uuid)",
        ).bind(config.split_parent).bind(config.allocation).fetch_one(&mut *lock).await?;
        if !still_spare {
            sqlx::query("UPDATE shop_orders SET status='failed',configuration=configuration-'variables' WHERE uuid=$1 AND status='paid'")
                .bind(order.uuid).execute(&mut *lock).await?;
            lock.commit().await?;
            return Ok(());
        }
    }
    let (node, allocation) = candidate(state, config, Some(order.uuid))
        .await?
        .ok_or_else(|| anyhow::anyhow!("no available hosting capacity"))?;
    let split_parent = if let Some(parent) = config.split_parent {
        let parent = Server::by_uuid(&state.database, parent).await?;
        match split_disk_floor(state, &parent, config.resources, order.user_uuid).await? {
            Some(floor) => Some((parent.uuid, floor)),
            None => {
                sqlx::query(
                    "UPDATE shop_orders SET status = 'failed' WHERE uuid = $1 AND status = 'paid'",
                )
                .bind(order.uuid)
                .execute(state.database.write())
                .await?;
                return Ok(());
            }
        }
    } else {
        None
    };
    let mut labels = indexmap::IndexMap::new();
    labels.insert(
        shared::models::node::SERVER_WORKLOAD_LABEL.into(),
        config.category.workload().into(),
    );
    if config.free {
        labels.insert(
            shared::models::node::FREE_SERVER_LABEL.into(),
            "true".into(),
        );
    }
    if config.extra_ports > 0 {
        labels.insert(shared::models::node::SHOP_PORTS_LABEL.into(), "true".into());
    }
    let limits = config.resources.limits();
    Server::create_for_shop(
        state,
        CreateServerOptions {
            node_uuid: node,
            owner_uuid: order.user_uuid,
            egg_uuid: config.egg,
            backup_configuration_uuid: None,
            allocation_uuid: Some(allocation),
            allocation_uuids: vec![],
            start_on_completion: false,
            skip_installer: false,
            external_id: None,
            name: config.name.as_str().into(),
            description: None,
            limits,
            pinned_cpus: vec![],
            startup: config.startup.as_str().into(),
            image: config.image.as_str().into(),
            labels,
            timezone: None,
            trash: None,
            hugepages_passthrough_enabled: false,
            kvm_passthrough_enabled: false,
            feature_limits: ApiServerFeatureLimits::new(
                1 + config.extra_ports,
                config.databases,
                config.snapshots,
                5,
            ),
            variables: config
                .variables
                .iter()
                .map(|(key, value)| (*key, value.as_str().into()))
                .collect(),
        },
        ShopServerProvision {
            order: order.uuid,
            split_parent,
            move_allocation: config.split_uses_spare,
        },
    )
    .await?;
    lock.commit().await?;
    Ok(())
}

async fn launch(state: &State, order: &Order) -> anyhow::Result<()> {
    use shared::models::{BaseModel, invalidate_cache_keys};
    let server_id = order
        .server_uuid
        .ok_or_else(|| anyhow::anyhow!("order is missing its server"))?;
    let server = Server::by_uuid(&state.database, server_id).await?;
    invalidate_cache_keys(&state.database, &server.cache_invalidation_keys()).await;
    if let Some(parent) = order.configuration.split_parent {
        if let Some(parent) = Server::by_uuid_optional(&state.database, parent).await? {
            invalidate_cache_keys(&state.database, &parent.cache_invalidation_keys()).await;
            parent.sync(state).await?;
        }
    }
    let node = server.node.fetch_cached(&state.database).await?;
    let wings = node.api_client(&state.database).await?;
    match wings.get_servers_server(server_id).await {
        Ok(_) => {}
        Err(wings_api::client::ApiHttpError::Http(StatusCode::NOT_FOUND, _)) => {
            node.deploy_server(
                &state.database,
                &wings_api::servers::post::RequestBody {
                    uuid: server_id,
                    start_on_completion: order.configuration.split_parent.is_none()
                        && matches!(
                            order.configuration.category,
                            Category::Minecraft | Category::Game
                        ),
                    skip_scripts: false,
                },
            )
            .await?;
        }
        Err(err) => return Err(anyhow::Error::from(err)),
    }
    let mut tx = state.database.write().begin().await?;
    if order.configuration.free || order.configuration.terms.is_some() {
        billing::start(
            &mut tx,
            order.uuid,
            server_id,
            order.user_uuid,
            order.configuration.terms.as_ref(),
        )
        .await?;
    }
    if order.configuration.requires_hostname {
        sqlx::query("UPDATE server_domains SET server_uuid=$1, shop_order_uuid=NULL WHERE shop_order_uuid=$2")
            .bind(server_id).bind(order.uuid).execute(&mut *tx).await?;
    }
    if order.amount > 0 && order.configuration.split_parent.is_none() {
        sqlx::query("INSERT INTO discord_notifications (guild_id,event,reference,channel_id)
                     SELECT guild_id,event,$1,channel_id FROM discord_channels WHERE event='server_purchase' ON CONFLICT DO NOTHING")
            .bind(server_id).execute(&mut *tx).await?;
    }
    sqlx::query(
        "UPDATE shop_orders SET status = 'complete', configuration = configuration - 'variables'
         WHERE uuid = $1 AND status = 'launching'",
    )
    .bind(order.uuid)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn process_queue(state: &State) -> anyhow::Result<()> {
    for _ in 0..12 {
        let order: Option<Order> = sqlx::query_as(
            "UPDATE shop_orders SET next_attempt = now() + interval '2 minutes'
             WHERE uuid = (SELECT uuid FROM shop_orders
                WHERE status IN ('awaiting_payment', 'paid', 'launching') AND next_attempt <= now()
                ORDER BY next_attempt, uuid LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING *",
        )
        .fetch_optional(state.database.write())
        .await?;
        let Some(order) = order else { break };
        let result = match order.status.as_str() {
            "awaiting_payment" => check_card(state, &order).await,
            "paid" if order.configuration.renewal.is_some() => {
                billing::apply_renewal(state, &order).await
            }
            "paid" => provision(state, &order).await,
            "launching" => launch(state, &order).await,
            _ => continue,
        };
        if let Err(err) = result {
            tracing::warn!(order = %order.uuid, phase = %order.status, error = %err, "shop order will retry");
        }
    }
    Ok(())
}

async fn lock_capacity(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(632910447)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn split_disk_floor(
    state: &State,
    parent: &Server,
    resources: Resources,
    user: Uuid,
) -> anyhow::Result<Option<i64>> {
    if parent.owner.uuid != user
        || !parent.is_minecraft()
        || parent.status.is_some()
        || parent.suspended
        || parent.destination_node.is_some()
        || parent.memory < resources.memory + 1024
        || parent.cpu < resources.cpu + 50
        || parent.disk < resources.disk + MIN_DISK
    {
        return Ok(None);
    }
    let node = parent.node.fetch_cached(&state.database).await?;
    let usage = node
        .api_client(&state.database)
        .await?
        .get_servers_server_utilization(parent.uuid)
        .await
        .map_err(anyhow::Error::from)?
        .utilization;
    let minimum_disk =
        MIN_DISK.max(i64::try_from(usage.disk_bytes.div_ceil(1024 * 1024))?.saturating_add(256));
    Ok((matches!(usage.state, wings_api::ServerState::Offline)
        && parent.disk - resources.disk >= minimum_disk)
        .then_some(minimum_disk))
}

#[derive(Deserialize)]
pub(super) struct SplitRequest {
    id: Uuid,
    name: String,
    resources: Resources,
    allocation: Uuid,
}

pub(super) async fn split(
    state: GetState,
    user: GetUser,
    auth: GetAuthMethod,
    impersonator: GetUserImpersonator,
    server: shared::models::server::GetServer,
    Payload(request): Payload<SplitRequest>,
) -> ApiResponseResult {
    interactive(auth, impersonator)?;
    if server.owner.uuid != user.uuid || !server.is_minecraft() {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Only a Minecraft server owner can split its resources.",
        ));
    }
    billing::check_split(&state, server.uuid).await?;
    if !name_ok(&request.name)
        || !request.resources.sane(Resources {
            memory: 1024,
            disk: MIN_DISK,
            cpu: 50,
        })
    {
        return Err(invalid(
            "Enter a name and select at least 1 GB RAM, 1 GB disk, and 50% CPU.",
        ));
    }
    let mut tx = state.database.write().begin().await?;
    lock_capacity(&mut tx).await?;
    let existing: Option<Order> =
        sqlx::query_as("SELECT * FROM shop_orders WHERE uuid = $1 AND user_uuid = $2")
            .bind(request.id)
            .bind(user.uuid)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(order) = existing {
        return ApiResponse::new_serialized(order.summary()).ok();
    }
    let in_progress: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shop_orders WHERE configuration->>'split_parent' = $1
             AND status IN ('paid', 'launching'))",
    )
    .bind(server.uuid.to_string())
    .fetch_one(&mut *tx)
    .await?;
    if in_progress {
        return Err(error(
            StatusCode::CONFLICT,
            "A split is already in progress for this server.",
        ));
    }
    if split_disk_floor(&state, &server, request.resources, user.uuid)
        .await?
        .is_none()
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Stop the server and leave enough RAM, CPU and disk on it.",
        ));
    }
    let node = server.node.fetch_cached(&state.database).await?;
    let spare: Uuid = sqlx::query_scalar(
        "SELECT sa.allocation_uuid FROM server_allocations sa JOIN servers s ON s.uuid=sa.server_uuid
         WHERE sa.uuid=$1 AND s.uuid=$2 AND sa.uuid IS DISTINCT FROM s.allocation_uuid",
    )
    .bind(request.allocation)
    .bind(server.uuid)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| invalid("Select a spare IP and port already assigned to this server."))?;
    let variables = shared::models::server_variable::ServerVariable::all_by_server_uuid_egg_uuid(
        &state.database,
        server.uuid,
        server.egg.uuid,
    )
    .await?;
    let mut config = Configuration {
        name: request.name.trim().to_owned(),
        product: "Minecraft split".to_owned(),
        free: false,
        requires_hostname: false,
        category: Category::Minecraft,
        egg: server.egg.uuid,
        image: server.image.to_string(),
        startup: server.startup.to_string(),
        variables: variables
            .into_iter()
            .map(|v| (v.variable.uuid, v.value))
            .collect(),
        region: node.location.uuid,
        resources: request.resources,
        snapshots: 0,
        databases: 0,
        extra_ports: 0,
        split_parent: Some(server.uuid),
        split_uses_spare: true,
        checkout_base: None,
        node: None,
        allocation: Some(spare),
        terms: None,
        renewal: None,
    };
    let (node, allocation) = candidate(&state, &config, None).await?.ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "The spare allocation or its node is unavailable for a split.",
        )
    })?;
    config.node = Some(node);
    config.allocation = Some(allocation);
    let order: Order = sqlx::query_as(
        "INSERT INTO shop_orders (uuid, user_uuid, configuration, amount, status)
         VALUES ($1,$2,$3,0,'paid') RETURNING *",
    )
    .bind(request.id)
    .bind(user.uuid)
    .bind(Json(config))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    ApiResponse::new_serialized(order.summary()).ok()
}
