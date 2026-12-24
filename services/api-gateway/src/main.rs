//! `api-gateway`: primary OpenAPI 3.1 REST microservice composing reusable `app-*` crates.

use app_auth::{AuthPrincipal, AuthProvider, SESSION_COOKIE_NAME, SingleOwnerAuth, require_auth};
use app_cache::{CacheStore, PooledRedisCache, get_json, set_json};
use app_config::AppConfig;
use app_core::{AppError, PageRequest, RequestContext, validate_non_empty};
use app_db::ItemRepository;
use app_events::{EventPublisher, JetStreamPublisher, publish_event, subjects};
use app_http::{ApiError, DependencyStatus, ErrorBody, HealthStatus, render_metrics};
use app_pools::{AsyncTaskPool, DbPool, HttpClientPool, QueuePool, RedisPool};
use app_resilience::RateLimiter;
use app_secrets::OpenBaoClient;
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header::SET_COOKIE},
    middleware,
    response::IntoResponse,
    routing::get,
};
use chrono::{DateTime, Utc};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_http::{request_id::MakeRequestUuid, trace::TraceLayer};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    config: Arc<AppConfig>,
    auth: Arc<dyn AuthProvider>,
    db: DbPool,
    items: ItemRepository,
    cache: Arc<dyn CacheStore>,
    events: Arc<dyn EventPublisher>,
    secrets: OpenBaoClient,
    login_limiter: RateLimiter,
    async_pool: AsyncTaskPool,
    metrics: PrometheusHandle,
}

#[derive(Debug, Deserialize, ToSchema)]
struct CreateItemRequest {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
struct ItemDto {
    id: Uuid,
    name: String,
    description: String,
    metadata: serde_json::Value,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    page: Option<u64>,
    per_page: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
struct ItemPageDto {
    items: Vec<ItemDto>,
    page: u64,
    per_page: u64,
    total: u64,
}

impl From<app_db::item::Model> for ItemDto {
    fn from(m: app_db::item::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            description: m.description,
            metadata: m.metadata,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
struct ServiceNamesDto {
    api_gateway: String,
    event_worker: String,
    ml_service: String,
    migrator: String,
    ui: String,
    scaffold_demo: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct PlatformMetaDto {
    project_name: String,
    service_name: String,
    environment: String,
    services: ServiceNamesDto,
}

fn resolve_service_name(config: &AppConfig) -> String {
    if config.service_name == "app" {
        config.api_gateway_name.clone()
    } else {
        config.service_name.clone()
    }
}

#[derive(Debug, Deserialize, ToSchema)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct AuthStatusDto {
    authenticated: bool,
    subject: String,
    method: String,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Enterprise Rust Platform — API Gateway",
        version = "0.1.0",
        description = "OpenAPI 3.1 contract for the containerized pure-Rust API gateway."
    ),
    components(schemas(
        LoginRequest,
        AuthStatusDto,
        CreateItemRequest,
        ItemDto,
        ItemPageDto,
        PlatformMetaDto,
        ServiceNamesDto,
        ErrorBody,
        HealthStatus,
        DependencyStatus
    ))
)]
struct ApiDoc;

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--dump-openapi") {
        let (_, api) = OpenApiRouter::<AppState>::with_openapi(ApiDoc::openapi())
            .routes(routes!(login))
            .routes(routes!(logout))
            .routes(routes!(me))
            .routes(routes!(platform_meta))
            .routes(routes!(list_items, create_item))
            .routes(routes!(get_item, delete_item))
            .split_for_parts();
        println!("{}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }
    let config = Arc::new(AppConfig::from_env()?);
    let service_name = resolve_service_name(&config);
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    let db = DbPool::connect(&config).await?;
    let redis = RedisPool::connect(&config)?;
    let http = HttpClientPool::build(&config)?;
    let queue = QueuePool::connect(&config).await?;
    let publisher = JetStreamPublisher::new(queue);
    publisher.ensure_stream(&config.nats_stream_name).await?;

    let auth: Arc<dyn AuthProvider> = Arc::new(SingleOwnerAuth::from_config(&config));
    let state = AppState {
        config: Arc::clone(&config),
        auth: Arc::clone(&auth),
        items: ItemRepository::new(db.clone()),
        db,
        cache: Arc::new(PooledRedisCache::new(redis, service_name.clone())),
        events: Arc::new(publisher),
        secrets: OpenBaoClient::new(&config, http),
        login_limiter: RateLimiter::new(10, std::time::Duration::from_secs(60)),
        async_pool: AsyncTaskPool::new(config.async_pool_max_concurrency),
        metrics: _log_guard.metrics.clone(),
    };

    let (router, mut api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(login))
        .routes(routes!(logout))
        .routes(routes!(me))
        .routes(routes!(platform_meta))
        .routes(routes!(list_items, create_item))
        .routes(routes!(get_item, delete_item))
        .split_for_parts();
    api.info.title = format!("{} — {}", config.project_name, service_name);

    let openapi_json = Arc::new(api);
    let app: Router = router
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_handler))
        .route(
            "/openapi.json",
            get({
                let doc = Arc::clone(&openapi_json);
                move || {
                    let doc = Arc::clone(&doc);
                    async move { Json((*doc).clone()) }
                }
            }),
        )
        .layer(middleware::from_fn_with_state(auth, require_auth))
        .layer(tower_http::request_id::SetRequestIdLayer::x_request_id(
            MakeRequestUuid,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    let app = app_http::observe_router(app, service_name.clone());

    let listener = TcpListener::bind(&config.api_gateway_bind).await?;
    tracing::info!(bind = %config.api_gateway_bind, "api-gateway listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(app_http::shutdown_signal(service_name.clone()))
        .await?;
    Ok(())
}

async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    Json(HealthStatus {
        service: resolve_service_name(&state.config),
        status: "ok".to_string(),
        checks: Vec::new(),
    })
}

async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    let mut checks = Vec::with_capacity(4);
    checks.push(to_status("db", state.db.ping().await));
    checks.push(to_status("redis", state.cache.ping().await));
    checks.push(DependencyStatus {
        name: "nats".to_string(),
        ok: state.events.is_healthy(),
        detail: if state.events.is_healthy() {
            None
        } else {
            Some("disconnected".to_string())
        },
    });
    checks.push(to_status("openbao", state.secrets.health().await));

    let all_ok = checks.iter().all(|c| c.ok);
    let status = if all_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(HealthStatus {
            service: resolve_service_name(&state.config),
            status: if all_ok { "ok" } else { "degraded" }.to_string(),
            checks,
        }),
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated session issued", body = AuthStatusDto),
        (status = 401, description = "Invalid credentials", body = ErrorBody)
    )
)]
async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    state.login_limiter.check(&req.username).await?;
    let (token, principal) = state.auth.login(&req.username, &req.password)?;
    let cookie = format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        state.config.auth_session_ttl_secs
    );
    let mut headers = axum::http::HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        headers.insert(SET_COOKIE, val);
    }
    Ok((
        headers,
        Json(AuthStatusDto {
            authenticated: true,
            subject: principal.subject,
            method: principal.method,
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    responses((status = 204, description = "Session cleared"))
)]
async fn logout() -> impl IntoResponse {
    let mut headers = axum::http::HeaderMap::new();
    let clear = format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    if let Ok(val) = HeaderValue::from_str(&clear) {
        headers.insert(SET_COOKIE, val);
    }
    (StatusCode::NO_CONTENT, headers)
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    responses((status = 200, description = "Current authenticated owner", body = AuthStatusDto))
)]
async fn me(Extension(principal): Extension<AuthPrincipal>) -> Json<AuthStatusDto> {
    Json(AuthStatusDto {
        authenticated: true,
        subject: principal.subject,
        method: principal.method,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/meta",
    responses((status = 200, description = "Platform and microservice naming metadata", body = PlatformMetaDto))
)]
async fn platform_meta(State(state): State<AppState>) -> Json<PlatformMetaDto> {
    Json(PlatformMetaDto {
        project_name: state.config.project_name.clone(),
        service_name: resolve_service_name(&state.config),
        environment: state.config.app_env.clone(),
        services: ServiceNamesDto {
            api_gateway: state.config.api_gateway_name.clone(),
            event_worker: state.config.event_worker_name.clone(),
            ml_service: state.config.ml_service_name.clone(),
            migrator: state.config.migrator_name.clone(),
            ui: state.config.ui_name.clone(),
            scaffold_demo: state.config.scaffold_demo_name.clone(),
        },
    })
}

fn to_status(name: &str, res: app_core::AppResult<()>) -> DependencyStatus {
    match res {
        Ok(()) => DependencyStatus {
            name: name.to_string(),
            ok: true,
            detail: None,
        },
        Err(err) => DependencyStatus {
            name: name.to_string(),
            ok: false,
            detail: Some(err.public_message()),
        },
    }
}

async fn metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    render_metrics(&state.metrics)
}

#[utoipa::path(
    get,
    path = "/api/v1/items",
    responses((status = 200, description = "Paginated items", body = ItemPageDto))
)]
async fn list_items(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<ItemPageDto>, ApiError> {
    let page_req = PageRequest {
        page: q.page.unwrap_or(1),
        per_page: q.per_page.unwrap_or(20),
    };
    let res = state
        .async_pool
        .run_bounded(state.items.list(page_req))
        .await??;
    Ok(Json(ItemPageDto {
        items: res.items.into_iter().map(ItemDto::from).collect(),
        page: res.page,
        per_page: res.per_page,
        total: res.total,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/items",
    request_body = CreateItemRequest,
    responses(
        (status = 201, description = "Item created", body = ItemDto),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn create_item(
    State(state): State<AppState>,
    Json(payload): Json<CreateItemRequest>,
) -> Result<(StatusCode, Json<ItemDto>), ApiError> {
    let ctx = RequestContext::new("api-gateway");
    let name = validate_non_empty("name", &payload.name, 255)?;
    let metadata = if payload.metadata.is_null() {
        serde_json::json!({})
    } else {
        payload.metadata
    };
    let model = state
        .async_pool
        .run_bounded(state.items.create(name, payload.description, metadata))
        .await??;
    let dto = ItemDto::from(model);

    if let Err(err) = set_json(
        state.cache.as_ref(),
        &format!("item:{}", dto.id),
        &dto,
        state.config.redis_default_ttl_secs,
    )
    .await
    {
        tracing::warn!(error = %err, item_id = %dto.id, "cache warm failed after item creation");
    }

    if let Err(err) = publish_event(
        state.events.as_ref(),
        subjects::ITEM_CREATED,
        ctx.correlation_id,
        &dto,
    )
    .await
    {
        tracing::warn!(error = %err, item_id = %dto.id, "event publish failed after item creation");
    }

    Ok((StatusCode::CREATED, Json(dto)))
}

#[utoipa::path(
    get,
    path = "/api/v1/items/{id}",
    params(("id" = Uuid, Path, description = "Item UUID")),
    responses(
        (status = 200, description = "Item found", body = ItemDto),
        (status = 404, description = "Item not found", body = ErrorBody)
    )
)]
async fn get_item(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<ItemDto>, ApiError> {
    let key = format!("item:{id}");
    if let Ok(Some(cached)) = get_json::<ItemDto>(state.cache.as_ref(), &key).await {
        return Ok(Json(cached));
    }
    let found = state
        .async_pool
        .run_bounded(state.items.find_by_id(id))
        .await??
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let dto = ItemDto::from(found);
    let _ = set_json(
        state.cache.as_ref(),
        &key,
        &dto,
        state.config.redis_default_ttl_secs,
    )
    .await;
    Ok(Json(dto))
}

#[utoipa::path(
    delete,
    path = "/api/v1/items/{id}",
    params(("id" = Uuid, Path, description = "Item UUID")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "Not found"))
)]
async fn delete_item(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let removed = state
        .async_pool
        .run_bounded(state.items.delete(id))
        .await??;
    if !removed {
        return Err(ApiError::new(AppError::NotFound(format!(
            "item {id} not found"
        ))));
    }
    let _ = state.cache.del(&format!("item:{id}")).await;
    Ok(StatusCode::NO_CONTENT)
}
