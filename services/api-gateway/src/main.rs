//! `api-gateway`: primary OpenAPI 3.1 REST microservice composing reusable `app-*` crates.

use app_audit::{
    AuditEntry, AuditStore, NewAuditEntry, NewTrashEntry, SeaOrmAuditStore, TrashRecord,
};
use app_auth::{
    AuthMiddlewareState, AuthPrincipal, AuthProvider, SESSION_COOKIE_NAME, SingleOwnerAuth,
    extract_session_token, require_auth_with_revocation, revoked_session_cache_key,
};
use app_cache::{CacheStore, PooledRedisCache, get_or_load_json, jittered_ttl, set_json};
use app_config::AppConfig;
use app_core::{AppError, PageRequest, RequestContext, validate_non_empty};
use app_db::ItemRepository;
use app_events::{EventPublisher, JetStreamPublisher, publish_event, subjects};
use app_http::{
    ApiError, DependencyStatus, ErrorBody, HealthStatus, RequestCorrelationId,
    hydrate_and_validate_config, render_metrics,
};
use app_io::{TabularFormat, export_records};
use app_jobs::{
    JobEngine, JobRecord, JobRegistry, JobRunRecord, JobSchedule, JobSpec, SeaOrmJobStore,
};
use app_notify::{Notification, Notifier, NotifySeverity, build_notifier};
use app_pools::{
    AsyncTaskPool, DbPool, HttpClientPool, QueuePool, RedisPool, sea_orm::TransactionTrait,
};
use app_resilience::RateLimiter;
use app_secrets::check_openbao_health;
use app_storage::{BlobStore, LocalFsBlobStore};
use app_webhooks::verify_webhook_signature;
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header::SET_COOKIE},
    middleware,
    response::IntoResponse,
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, Utc};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::net::TcpListener;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

// FACTORY_ANCHOR:gateway_mods

#[derive(Clone)]
pub(crate) struct AppState {
    config: Arc<AppConfig>,
    auth: Arc<SingleOwnerAuth>,
    pub(crate) db: DbPool,
    items: ItemRepository,
    pub(crate) cache: Arc<dyn CacheStore>,
    pub(crate) events: Arc<dyn EventPublisher>,
    http: HttpClientPool,
    notifier: Arc<dyn Notifier>,
    audit: Arc<dyn AuditStore>,
    jobs: JobEngine,
    job_store: Arc<dyn app_jobs::JobStore>,
    storage: Arc<dyn BlobStore>,
    login_limiter: RateLimiter,
    pub(crate) async_pool: AsyncTaskPool,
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
    // DEMO_BEGIN
    scaffold_demo: String,
    // DEMO_END
}

#[derive(Debug, Serialize, ToSchema)]
struct PlatformMetaDto {
    project_name: String,
    service_name: String,
    environment: String,
    services: ServiceNamesDto,
}

#[derive(Debug, Deserialize, ToSchema)]
struct CreateJobRequest {
    name: String,
    kind: String,
    #[serde(default = "default_sched_type")]
    schedule_type: String,
    interval_secs: Option<u64>,
    cron_expr: Option<String>,
    #[serde(default)]
    payload: serde_json::Value,
    #[serde(default = "default_max_attempts")]
    max_attempts: i32,
}

fn default_sched_type() -> String {
    "once".to_string()
}

fn default_max_attempts() -> i32 {
    3
}

#[derive(Debug, Serialize, ToSchema)]
struct JobDto {
    id: Uuid,
    name: String,
    kind: String,
    status: String,
    schedule: String,
    progress_pct: i16,
    progress_message: String,
    attempts: i32,
    max_attempts: i32,
    cancel_requested: bool,
    last_error: Option<String>,
    next_run_at: Option<DateTime<Utc>>,
    last_run_at: Option<DateTime<Utc>>,
}

impl From<JobRecord> for JobDto {
    fn from(r: JobRecord) -> Self {
        let schedule = match r.schedule {
            JobSchedule::Once => "once".to_string(),
            JobSchedule::Interval { seconds } => format!("every {seconds}s"),
            JobSchedule::Cron { expression } => format!("cron({expression})"),
        };
        Self {
            id: r.id,
            name: r.name,
            kind: r.kind,
            status: r.status.as_str().to_string(),
            schedule,
            progress_pct: r.progress_pct,
            progress_message: r.progress_message,
            attempts: r.attempts,
            max_attempts: r.max_attempts,
            cancel_requested: r.cancel_requested,
            last_error: r.last_error,
            next_run_at: r.next_run_at,
            last_run_at: r.last_run_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
struct JobRunDto {
    id: Uuid,
    job_id: Uuid,
    status: String,
    attempt: i32,
    output: serde_json::Value,
    error_message: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

impl From<JobRunRecord> for JobRunDto {
    fn from(r: JobRunRecord) -> Self {
        Self {
            id: r.id,
            job_id: r.job_id,
            status: r.status.as_str().to_string(),
            attempt: r.attempt,
            output: r.output,
            error_message: r.error_message,
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
struct JobCancelResponse {
    id: Uuid,
    cancelled: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
struct PutBlobRequest {
    key: String,
    content_base64: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct BlobObjectDto {
    key: String,
    size_bytes: usize,
    content_base64: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
struct BlobListDto {
    keys: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct AlertmanagerAlert {
    status: String,
    #[serde(default)]
    labels: std::collections::HashMap<String, String>,
    #[serde(default)]
    annotations: std::collections::HashMap<String, String>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct AlertmanagerWebhookPayload {
    status: String,
    #[serde(default)]
    receiver: Option<String>,
    #[serde(default)]
    alerts: Vec<AlertmanagerAlert>,
}

#[derive(Debug, Serialize, ToSchema)]
struct AlertWebhookAckDto {
    forwarded: usize,
    failed: usize,
    status: String,
}

#[derive(Debug, Deserialize)]
struct AuditQuery {
    entity_type: Option<String>,
    limit: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
struct AuditEntryDto {
    id: Uuid,
    actor: String,
    action: String,
    entity_type: String,
    entity_id: String,
    payload: serde_json::Value,
    created_at: DateTime<Utc>,
}

impl From<AuditEntry> for AuditEntryDto {
    fn from(a: AuditEntry) -> Self {
        Self {
            id: a.id,
            actor: a.actor,
            action: a.action,
            entity_type: a.entity_type,
            entity_id: a.entity_id,
            payload: a.payload,
            created_at: a.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
struct TrashQuery {
    include_restored: Option<bool>,
    limit: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
struct TrashRecordDto {
    id: Uuid,
    entity_type: String,
    entity_id: String,
    actor: String,
    snapshot: serde_json::Value,
    deleted_at: DateTime<Utc>,
    restored_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
}

impl From<TrashRecord> for TrashRecordDto {
    fn from(t: TrashRecord) -> Self {
        Self {
            id: t.id,
            entity_type: t.entity_type,
            entity_id: t.entity_id,
            actor: t.actor,
            snapshot: t.snapshot,
            deleted_at: t.deleted_at,
            restored_at: t.restored_at,
            expires_at: t.expires_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
struct RestoreTrashResponse {
    restored: bool,
    trash_id: Uuid,
    restored_entity_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct ExportQuery {
    format: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct WebhookVerifyRequest {
    timestamp_secs: i64,
    signature: String,
    payload: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct WebhookVerifyDto {
    valid: bool,
    detail: String,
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
        CreateJobRequest,
        JobDto,
        JobRunDto,
        JobCancelResponse,
        PutBlobRequest,
        BlobObjectDto,
        BlobListDto,
        AlertmanagerAlert,
        AlertmanagerWebhookPayload,
        AlertWebhookAckDto,
        AuditEntryDto,
        TrashRecordDto,
        RestoreTrashResponse,
        WebhookVerifyRequest,
        WebhookVerifyDto,
        PlatformMetaDto,
        ServiceNamesDto,
        ErrorBody,
        HealthStatus,
        DependencyStatus,
        // FACTORY_ANCHOR:gateway_openapi_schemas
    ))
)]
struct ApiDoc;

fn api_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(login))
        .routes(routes!(logout))
        .routes(routes!(me))
        .routes(routes!(platform_meta))
        .routes(routes!(list_items, create_item))
        .routes(routes!(export_items))
        .routes(routes!(get_item, update_item, delete_item))
        .routes(routes!(list_jobs, create_job))
        .routes(routes!(cancel_job))
        .routes(routes!(list_job_runs))
        .routes(routes!(list_blobs, put_blob))
        .routes(routes!(get_blob, delete_blob))
        .routes(routes!(receive_alertmanager_webhook))
        .routes(routes!(list_audit_logs))
        .routes(routes!(list_trash_entries))
        .routes(routes!(restore_trash_entry))
        .routes(routes!(verify_inbound_webhook))
    // FACTORY_ANCHOR:gateway_routes
}

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--dump-openapi") {
        let (_, api) = api_router().split_for_parts();
        println!("{}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }
    let config = hydrate_and_validate_config("api-gateway").await?;
    let service_name = resolve_service_name(&config);
    let _log_guard = app_telemetry::init(&service_name, &config)?;
    let config = Arc::new(config);

    let db = DbPool::connect(&config).await?;
    let redis = RedisPool::connect(&config)?;
    let http = HttpClientPool::build(&config)?;
    let notifier = build_notifier(&config, http.clone());
    let queue = QueuePool::connect(&config).await?;
    let publisher = JetStreamPublisher::new(queue);
    publisher.ensure_stream(&config.nats_stream_name).await?;

    let async_pool = AsyncTaskPool::new(config.async_pool_max_concurrency);
    let job_store: Arc<dyn app_jobs::JobStore> = Arc::new(SeaOrmJobStore::new(db.clone()));
    let jobs = JobEngine::new(
        Arc::clone(&job_store),
        Arc::new(JobRegistry::new()),
        async_pool.clone(),
    );
    let storage: Arc<dyn BlobStore> = Arc::new(LocalFsBlobStore::new(&config.storage_local_dir));
    let audit: Arc<dyn AuditStore> = Arc::new(SeaOrmAuditStore::new(db.clone()));
    let cache: Arc<dyn CacheStore> = Arc::new(PooledRedisCache::new(redis, service_name.clone()));

    let concrete_auth = Arc::new(SingleOwnerAuth::from_config(&config));
    let auth_mw_state = AuthMiddlewareState {
        auth: concrete_auth.clone() as Arc<dyn AuthProvider>,
        revocation_cache: Some(Arc::clone(&cache)),
    };
    let state = AppState {
        config: Arc::clone(&config),
        auth: concrete_auth,
        items: ItemRepository::new(db.clone()),
        db,
        cache,
        events: Arc::new(publisher),
        http,
        notifier,
        audit,
        jobs,
        job_store,
        storage,
        login_limiter: RateLimiter::new(10, std::time::Duration::from_secs(60)),
        async_pool,
        metrics: _log_guard.metrics.clone(),
    };

    let (router, mut api) = api_router().split_for_parts();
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
        .layer(middleware::from_fn_with_state(
            auth_mw_state,
            require_auth_with_revocation,
        ))
        .with_state(state);
    let app = app_http::observe_router_with_timeout(
        app,
        service_name.clone(),
        std::time::Duration::from_secs(config.http_server_timeout_secs),
    );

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
    let dep_timeout = std::time::Duration::from_secs(2);
    let db_fut = tokio::time::timeout(dep_timeout, state.db.ping());
    let redis_fut = tokio::time::timeout(dep_timeout, state.cache.ping());
    let openbao_fut = tokio::time::timeout(
        dep_timeout,
        check_openbao_health(
            &state.http,
            &state.config.openbao_addr,
            state.config.is_production(),
        ),
    );
    let (db_res, redis_res, openbao_res) = tokio::join!(db_fut, redis_fut, openbao_fut);

    let nats_ok = state.events.is_healthy();
    let checks = vec![
        to_status(
            "db",
            db_res.unwrap_or_else(|_| Err(AppError::Unavailable("db ping timeout".to_string()))),
        ),
        to_status(
            "redis",
            redis_res
                .unwrap_or_else(|_| Err(AppError::Unavailable("redis ping timeout".to_string()))),
        ),
        DependencyStatus {
            name: "nats".to_string(),
            ok: nats_ok,
            detail: (!nats_ok).then(|| "disconnected".to_string()),
        },
        to_status(
            "openbao",
            openbao_res
                .unwrap_or_else(|_| Err(AppError::Unavailable("openbao timeout".to_string()))),
        ),
    ];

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

fn client_ip_key(headers: &HeaderMap) -> &str {
    // Use the rightmost proxy-appended entry so clients cannot spoof leftmost X-Forwarded-For values.
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next_back())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local")
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated session issued", body = AuthStatusDto),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 429, description = "Rate limit exceeded", body = ErrorBody)
    )
)]
async fn login(
    State(state): State<AppState>,
    req_headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let limit_key = format!("{}:{}", client_ip_key(&req_headers), req.username);
    state.login_limiter.check(&limit_key).await?;
    let (token, principal) = state.auth.login_async(&req.username, &req.password).await?;
    let secure = if state.config.session_cookie_secure() {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}",
        state.config.auth_session_ttl_secs
    );
    let mut headers = HeaderMap::new();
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
    responses((status = 204, description = "Session cleared and revoked server-side"))
)]
async fn logout(State(state): State<AppState>, req_headers: HeaderMap) -> impl IntoResponse {
    if let Some(token) = extract_session_token(&req_headers) {
        let ttl = state.config.auth_session_ttl_secs.max(1);
        let key = revoked_session_cache_key(&token);
        if let Err(err) = state.cache.set_raw(&key, "1", ttl).await {
            tracing::warn!(error = %err, "failed to record session revocation in cache");
        }
    }
    let mut headers = HeaderMap::new();
    let secure = if state.config.session_cookie_secure() {
        "; Secure"
    } else {
        ""
    };
    let clear =
        format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}");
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
            // DEMO_BEGIN
            scaffold_demo: state.config.scaffold_demo_name.clone(),
            // DEMO_END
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
    Extension(principal): Extension<AuthPrincipal>,
    req_corr: Option<Extension<RequestCorrelationId>>,
    Json(payload): Json<CreateItemRequest>,
) -> Result<(StatusCode, Json<ItemDto>), ApiError> {
    let mut ctx = RequestContext::new(resolve_service_name(&state.config));
    if let Some(Extension(rid)) = req_corr
        && let Some(parsed) = rid.as_uuid()
    {
        ctx.correlation_id = parsed;
    }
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

    if let Err(err) = state
        .audit
        .append_audit(NewAuditEntry {
            actor: principal.subject,
            action: "item.created".to_string(),
            entity_type: "item".to_string(),
            entity_id: dto.id.to_string(),
            payload: serde_json::json!({ "name": dto.name }),
        })
        .await
    {
        tracing::warn!(error = %err, item_id = %dto.id, "audit log failed on item create");
    }

    if let Err(err) = set_json(
        state.cache.as_ref(),
        &format!("item:{}", dto.id),
        &dto,
        jittered_ttl(state.config.redis_default_ttl_secs),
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
    let items = state.items.clone();
    let async_pool = state.async_pool.clone();
    let dto = get_or_load_json(
        state.cache.as_ref(),
        &key,
        state.config.redis_default_ttl_secs,
        || async move {
            let found = async_pool
                .run_bounded(items.find_by_id(id))
                .await??
                .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
            Ok(ItemDto::from(found))
        },
    )
    .await?;
    Ok(Json(dto))
}

#[utoipa::path(
    put,
    path = "/api/v1/items/{id}",
    params(("id" = Uuid, Path, description = "Item UUID")),
    request_body = CreateItemRequest,
    responses(
        (status = 200, description = "Item updated", body = ItemDto),
        (status = 404, description = "Item not found", body = ErrorBody)
    )
)]
async fn update_item(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
    Path(id): Path<Uuid>,
    Json(payload): Json<CreateItemRequest>,
) -> Result<Json<ItemDto>, ApiError> {
    let name = validate_non_empty("name", &payload.name, 255)?;
    let metadata = if payload.metadata.is_null() {
        serde_json::json!({})
    } else {
        payload.metadata
    };
    let updated = state
        .async_pool
        .run_bounded(state.items.update(id, name, payload.description, metadata))
        .await??
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let dto = ItemDto::from(updated);
    if let Err(err) = state.cache.del(&format!("item:{id}")).await {
        tracing::warn!(error = %err, item_id = %id, "cache invalidation failed after item update");
    }
    if let Err(err) = state
        .audit
        .append_audit(NewAuditEntry {
            actor: principal.subject,
            action: "item.updated".to_string(),
            entity_type: "item".to_string(),
            entity_id: id.to_string(),
            payload: serde_json::json!({ "name": dto.name }),
        })
        .await
    {
        tracing::warn!(error = %err, item_id = %id, "audit log failed on item update");
    }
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
    Extension(principal): Extension<AuthPrincipal>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let tx = state
        .db
        .conn()
        .begin()
        .await
        .map_err(|e| AppError::Database(format!("begin delete tx failed: {e}")))?;
    let existing = ItemRepository::find_by_id_with_conn(&tx, id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let snapshot = serde_json::json!({
        "id": existing.id,
        "name": existing.name,
        "description": existing.description,
        "metadata": existing.metadata,
    });
    SeaOrmAuditStore::move_to_trash_with_conn(
        &tx,
        NewTrashEntry {
            entity_type: "item".to_string(),
            entity_id: id.to_string(),
            actor: principal.subject.clone(),
            snapshot,
            retention_days: 30,
        },
    )
    .await?;
    let removed = ItemRepository::delete_with_conn(&tx, id).await?;
    if !removed {
        return Err(ApiError::new(AppError::NotFound(format!(
            "item {id} not found"
        ))));
    }
    SeaOrmAuditStore::append_audit_with_conn(
        &tx,
        NewAuditEntry {
            actor: principal.subject,
            action: "item.deleted".to_string(),
            entity_type: "item".to_string(),
            entity_id: id.to_string(),
            payload: serde_json::json!({ "name": existing.name }),
        },
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::Database(format!("commit delete tx failed: {e}")))?;
    if let Err(err) = state.cache.del(&format!("item:{id}")).await {
        tracing::warn!(error = %err, item_id = %id, "cache invalidation failed after item deletion");
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/jobs",
    responses((status = 200, description = "Recent background and scheduled jobs", body = Vec<JobDto>))
)]
async fn list_jobs(State(state): State<AppState>) -> Result<Json<Vec<JobDto>>, ApiError> {
    let items = state.jobs.list(100).await?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/jobs",
    request_body = CreateJobRequest,
    responses(
        (status = 201, description = "Job enqueued (executed by event-worker scheduler)", body = JobDto),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn create_job(
    State(state): State<AppState>,
    Json(req): Json<CreateJobRequest>,
) -> Result<(StatusCode, Json<JobDto>), ApiError> {
    let name = validate_non_empty("name", &req.name, 255)?;
    let kind = validate_non_empty("kind", &req.kind, 128)?;
    let schedule = app_jobs::parse_job_schedule(
        Some(req.schedule_type.as_str()),
        req.interval_secs,
        req.cron_expr.as_deref(),
    )?;
    let payload = if req.payload.is_null() {
        serde_json::json!({})
    } else {
        req.payload
    };
    let rec = state
        .job_store
        .create(JobSpec {
            name,
            kind,
            schedule,
            payload,
            max_attempts: req.max_attempts.clamp(1, 20),
        })
        .await?;
    app_telemetry::record_event("jobs_enqueued_total", "kind", rec.kind.clone());
    Ok((StatusCode::CREATED, Json(rec.into())))
}

#[utoipa::path(
    post,
    path = "/api/v1/jobs/{id}/cancel",
    params(("id" = Uuid, Path, description = "Job UUID")),
    responses((status = 200, description = "Cancellation request result", body = JobCancelResponse))
)]
async fn cancel_job(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<JobCancelResponse>, ApiError> {
    let cancelled = state.jobs.cancel(id).await?;
    Ok(Json(JobCancelResponse { id, cancelled }))
}

#[utoipa::path(
    get,
    path = "/api/v1/jobs/{id}/runs",
    params(("id" = Uuid, Path, description = "Job UUID")),
    responses((status = 200, description = "Job execution run history", body = Vec<JobRunDto>))
)]
async fn list_job_runs(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<JobRunDto>>, ApiError> {
    let runs = state.jobs.runs(id, 50).await?;
    Ok(Json(runs.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/blobs",
    responses((status = 200, description = "List stored blob keys", body = BlobListDto))
)]
async fn list_blobs(State(state): State<AppState>) -> Result<Json<BlobListDto>, ApiError> {
    let keys = state.storage.list("").await?;
    Ok(Json(BlobListDto { keys }))
}

#[utoipa::path(
    post,
    path = "/api/v1/blobs",
    request_body = PutBlobRequest,
    responses(
        (status = 201, description = "Blob stored", body = BlobObjectDto),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn put_blob(
    State(state): State<AppState>,
    Json(req): Json<PutBlobRequest>,
) -> Result<(StatusCode, Json<BlobObjectDto>), ApiError> {
    let key = validate_non_empty("key", &req.key, 255)?;
    let bytes = BASE64
        .decode(&req.content_base64)
        .map_err(|e| AppError::Validation(format!("invalid base64 payload: {e}")))?;
    if bytes.len() > 1024 * 1024 {
        return Err(ApiError::new(AppError::Validation(
            "blob exceeds 1 MiB JSON upload limit".to_string(),
        )));
    }
    let size_bytes = bytes.len();
    state.storage.put(&key, bytes).await?;
    Ok((
        StatusCode::CREATED,
        Json(BlobObjectDto {
            key,
            size_bytes,
            content_base64: None,
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/blobs/{*key}",
    params(("key" = String, Path, description = "Blob key (supports nested slash paths)")),
    responses(
        (status = 200, description = "Blob retrieved", body = BlobObjectDto),
        (status = 404, description = "Blob not found", body = ErrorBody)
    )
)]
async fn get_blob(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<BlobObjectDto>, ApiError> {
    let data = state
        .storage
        .get(&key)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("blob '{key}' not found")))?;
    let size_bytes = data.len();
    Ok(Json(BlobObjectDto {
        key,
        size_bytes,
        content_base64: Some(BASE64.encode(data)),
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/blobs/{*key}",
    params(("key" = String, Path, description = "Blob key (supports nested slash paths)")),
    responses((status = 204, description = "Blob deleted"), (status = 404, description = "Not found"))
)]
async fn delete_blob(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state.storage.delete(&key).await?;
    if !deleted {
        return Err(ApiError::new(AppError::NotFound(format!(
            "blob '{key}' not found"
        ))));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/alerts/webhook",
    request_body = AlertmanagerWebhookPayload,
    responses(
        (status = 200, description = "Alertmanager batch processed and forwarded", body = AlertWebhookAckDto),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
async fn receive_alertmanager_webhook(
    State(state): State<AppState>,
    Json(payload): Json<AlertmanagerWebhookPayload>,
) -> Result<Json<AlertWebhookAckDto>, ApiError> {
    let mut forwarded = 0usize;
    let mut failed = 0usize;
    let receiver = payload.receiver.as_deref().unwrap_or("owner-notify");

    for alert in &payload.alerts {
        let name = alert
            .labels
            .get("alertname")
            .map(String::as_str)
            .unwrap_or("UnnamedAlert");
        let service = alert
            .labels
            .get("service")
            .or_else(|| alert.labels.get("job"))
            .map(String::as_str)
            .unwrap_or("platform");
        let severity = match alert
            .labels
            .get("severity")
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("critical") => NotifySeverity::Critical,
            Some("warning") => NotifySeverity::Warning,
            _ => NotifySeverity::Info,
        };
        let summary = alert
            .annotations
            .get("summary")
            .or_else(|| alert.annotations.get("description"))
            .cloned()
            .unwrap_or_else(|| format!("alert status: {} (receiver: {receiver})", alert.status));
        let notification = Notification {
            title: format!("[{}] {name} ({service})", alert.status.to_ascii_uppercase()),
            message: summary,
            severity,
        };
        match state.notifier.send(&notification).await {
            Ok(()) => forwarded += 1,
            Err(err) => {
                failed += 1;
                tracing::warn!(
                    alert = name,
                    service,
                    error = %err,
                    "failed to forward alertmanager notification"
                );
            }
        }
    }

    tracing::info!(
        batch_status = %payload.status,
        receiver,
        forwarded,
        failed,
        "alertmanager webhook batch processed"
    );
    if failed > 0 && forwarded == 0 {
        return Err(ApiError::new(AppError::Upstream(format!(
            "failed to forward all {failed} alertmanager notification(s)"
        ))));
    }
    Ok(Json(AlertWebhookAckDto {
        forwarded,
        failed,
        status: if failed == 0 {
            "ok".to_string()
        } else {
            "partial".to_string()
        },
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/items/export",
    responses(
        (status = 200, description = "Exported items in csv, json, or ndjson format", content_type = "text/plain"),
        (status = 400, description = "Unsupported format", body = ErrorBody)
    )
)]
async fn export_items(
    State(state): State<AppState>,
    Query(q): Query<ExportQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let raw_fmt = q.format.as_deref().unwrap_or("json");
    let fmt = TabularFormat::parse(raw_fmt)?;
    let mut all_dtos: Vec<ItemDto> = Vec::new();
    for page_num in 1..=100_u64 {
        let page = state
            .async_pool
            .run_bounded(state.items.list(PageRequest {
                page: page_num,
                per_page: 100,
            }))
            .await??;
        let total = page.total;
        if page.items.is_empty() {
            break;
        }
        all_dtos.extend(page.items.into_iter().map(ItemDto::from));
        if (all_dtos.len() as u64) >= total {
            break;
        }
    }
    let exported_count = all_dtos.len();
    let body = export_records(fmt, &all_dtos)?;
    let ext = match fmt {
        TabularFormat::Csv => "csv",
        TabularFormat::Json => "json",
        TabularFormat::Ndjson => "ndjson",
    };
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(fmt.content_type()) {
        headers.insert(axum::http::header::CONTENT_TYPE, val);
    }
    if let Ok(val) = HeaderValue::from_str(&exported_count.to_string()) {
        headers.insert("x-exported-rows", val);
    }
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"items.{ext}\"")) {
        headers.insert(axum::http::header::CONTENT_DISPOSITION, val);
    }
    Ok((headers, body))
}

#[utoipa::path(
    get,
    path = "/api/v1/audit",
    responses((status = 200, description = "Immutable audit log entries", body = Vec<AuditEntryDto>))
)]
async fn list_audit_logs(
    State(state): State<AppState>,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntryDto>>, ApiError> {
    let entries = state
        .audit
        .list_audit(q.limit.unwrap_or(100), q.entity_type.as_deref())
        .await?;
    Ok(Json(entries.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/trash",
    responses((status = 200, description = "Soft-deleted records in trash bin", body = Vec<TrashRecordDto>))
)]
async fn list_trash_entries(
    State(state): State<AppState>,
    Query(q): Query<TrashQuery>,
) -> Result<Json<Vec<TrashRecordDto>>, ApiError> {
    let entries = state
        .audit
        .list_trash(q.limit.unwrap_or(100), q.include_restored.unwrap_or(false))
        .await?;
    Ok(Json(entries.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/trash/{id}/restore",
    params(("id" = Uuid, Path, description = "Trash entry UUID")),
    responses(
        (status = 200, description = "Trash entry restored", body = RestoreTrashResponse),
        (status = 404, description = "Trash entry not found or already restored", body = ErrorBody)
    )
)]
async fn restore_trash_entry(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
    Path(id): Path<Uuid>,
) -> Result<Json<RestoreTrashResponse>, ApiError> {
    let tx = state
        .db
        .conn()
        .begin()
        .await
        .map_err(|e| AppError::Database(format!("begin restore tx failed: {e}")))?;
    let entry = SeaOrmAuditStore::restore_from_trash_with_conn(&tx, id)
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!("trash entry {id} not found, expired, or restored"))
        })?;
    if entry.entity_type != "item" {
        return Err(ApiError::new(AppError::Validation(format!(
            "restore not supported for entity_type '{}'",
            entry.entity_type
        ))));
    }
    let original_id = entry
        .snapshot
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .or_else(|| Uuid::parse_str(&entry.entity_id).ok())
        .unwrap_or_else(Uuid::now_v7);
    let name = entry
        .snapshot
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("restored-item")
        .to_string();
    let description = entry
        .snapshot
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let metadata = entry
        .snapshot
        .get("metadata")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let created =
        ItemRepository::create_with_id_and_conn(&tx, original_id, name, description, metadata)
            .await?;
    SeaOrmAuditStore::append_audit_with_conn(
        &tx,
        NewAuditEntry {
            actor: principal.subject,
            action: "item.restored".to_string(),
            entity_type: "item".to_string(),
            entity_id: created.id.to_string(),
            payload: serde_json::json!({ "trash_id": id }),
        },
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::Database(format!("commit restore tx failed: {e}")))?;
    Ok(Json(RestoreTrashResponse {
        restored: true,
        trash_id: id,
        restored_entity_id: Some(created.id),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/webhooks/verify",
    request_body = WebhookVerifyRequest,
    responses((status = 200, description = "HMAC-SHA256 signature verification outcome", body = WebhookVerifyDto))
)]
async fn verify_inbound_webhook(
    State(state): State<AppState>,
    Json(req): Json<WebhookVerifyRequest>,
) -> Json<WebhookVerifyDto> {
    let Some(secret) = state
        .config
        .webhook_signing_secret
        .as_ref()
        .or(state.config.notify_webhook_secret.as_ref())
    else {
        return Json(WebhookVerifyDto {
            valid: false,
            detail: "webhook signing secret is not configured (set WEBHOOK_SIGNING_SECRET)"
                .to_string(),
        });
    };
    match verify_webhook_signature(
        secret,
        req.timestamp_secs,
        &req.signature,
        req.payload.as_bytes(),
        300,
    ) {
        Ok(()) => Json(WebhookVerifyDto {
            valid: true,
            detail: "signature verified within 300s window".to_string(),
        }),
        Err(err) => Json(WebhookVerifyDto {
            valid: false,
            detail: err.public_message(),
        }),
    }
}
