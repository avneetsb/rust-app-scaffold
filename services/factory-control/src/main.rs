//! `factory-control`: opt-in localhost-only Factory Studio control plane (`--profile studio`).
//!
//! Strictly disabled when `APP_ENV=production`. Reuses `app-auth`, `app-http`, `app-jobs`,
//! `app-llm`, `app-notify`, `app-pools`, `app-secrets`, and `xtask` compiler primitives.

mod studio;

use app_auth::{AuthMiddlewareState, AuthProvider, SingleOwnerAuth, require_auth_with_revocation};
use app_cache::{CacheStore, PooledRedisCache};
use app_config::AppConfig;
use app_core::AppError;
use app_events::{EventPublisher, JetStreamPublisher};
use app_http::{
    ApiError, DependencyStatus, ErrorBody, HealthStatus, hydrate_and_validate_config,
    render_metrics,
};
use app_jobs::{JobEngine, JobRegistry, SeaOrmJobStore};
use app_llm::{LlmClient, build_llm_client};
use app_notify::{Notification, Notifier, NotifySeverity, build_notifier};
use app_pools::{AsyncTaskPool, DbPool, HttpClientPool, QueuePool, RedisPool};
use app_secrets::check_openbao_health;
use axum::{
    Json, Router, extract::State, http::StatusCode, middleware, response::IntoResponse,
    routing::get,
};
use metrics_exporter_prometheus::PrometheusHandle;
use sea_orm::{ConnectionTrait, Statement};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use studio::{
    BackupArchiveDto, BlueprintDto, DoctorCheckDto, IncidentDto, IncidentsResponse,
    IntegrationsDto, SelfHealRequest, SelfHealResponse, SnapshotTagDto, SpecApplyRequest,
    SpecApplyResponse, SpecDraftRequest, SpecDraftResponse, SpecFilePreviewDto, SpecPreviewRequest,
    SpecPreviewResponse, StudioDoctorDto, StudioStatusDto, TimeMachineDto, WorktreeTxDto,
    apply_spec_yaml, build_studio_doctor, create_snapshot_tag, discover_blueprints,
    draft_spec_deterministic, extract_yaml_block, preview_spec_yaml, scan_timemachine,
    translate_incidents, uncompile_spec_yaml,
};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(Clone)]
struct StudioState {
    config: Arc<AppConfig>,
    service_name: String,
    workspace_dir: PathBuf,
    db: DbPool,
    cache: Arc<dyn CacheStore>,
    events: Arc<dyn EventPublisher>,
    jobs: JobEngine,
    http: HttpClientPool,
    llm: Option<Arc<dyn LlmClient>>,
    notifier: Arc<dyn Notifier>,
    apply_lock: Arc<Mutex<()>>,
    metrics: PrometheusHandle,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Factory Studio Control Plane",
        version = "0.1.0",
        description = "Opt-in localhost-only OpenAPI 3.1 contract for interactive Factory Studio."
    ),
    components(schemas(
        StudioStatusDto,
        DoctorCheckDto,
        StudioDoctorDto,
        BlueprintDto,
        SpecFilePreviewDto,
        SpecPreviewRequest,
        SpecPreviewResponse,
        SpecApplyRequest,
        SpecApplyResponse,
        SpecDraftRequest,
        SpecDraftResponse,
        SnapshotTagDto,
        BackupArchiveDto,
        WorktreeTxDto,
        TimeMachineDto,
        IncidentDto,
        IncidentsResponse,
        SelfHealRequest,
        SelfHealResponse,
        IntegrationsDto,
        DependencyStatus,
        ErrorBody,
        HealthStatus
    ))
)]
struct StudioApiDoc;

fn studio_router() -> OpenApiRouter<StudioState> {
    OpenApiRouter::with_openapi(StudioApiDoc::openapi())
        .routes(routes!(get_status))
        .routes(routes!(get_doctor))
        .routes(routes!(list_blueprints))
        .routes(routes!(draft_spec))
        .routes(routes!(preview_spec))
        .routes(routes!(apply_spec))
        .routes(routes!(uncompile_spec))
        .routes(routes!(get_timemachine))
        .routes(routes!(get_incidents))
        .routes(routes!(run_self_heal))
        .routes(routes!(get_integrations))
}

fn resolve_service_name(config: &AppConfig) -> String {
    if config.service_name == "app" {
        config.factory_control_name.clone()
    } else {
        config.service_name.clone()
    }
}

fn notify_channel_name(config: &AppConfig) -> String {
    if config
        .notify_ntfy_url
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        "ntfy".to_string()
    } else if config
        .notify_webhook_url
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        "webhook".to_string()
    } else {
        "log".to_string()
    }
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

async fn dependency_statuses(state: &StudioState) -> Vec<DependencyStatus> {
    let dep_timeout = Duration::from_secs(2);
    let (db_res, redis_res, openbao_res) = tokio::join!(
        tokio::time::timeout(dep_timeout, state.db.ping()),
        tokio::time::timeout(dep_timeout, state.cache.ping()),
        tokio::time::timeout(
            dep_timeout,
            check_openbao_health(
                &state.http,
                &state.config.openbao_addr,
                state.config.is_production(),
            ),
        ),
    );
    let nats_ok = state.events.is_healthy();
    vec![
        to_status(
            "db",
            db_res.unwrap_or_else(|_| Err(AppError::Unavailable("db timeout".to_string()))),
        ),
        to_status(
            "redis",
            redis_res.unwrap_or_else(|_| Err(AppError::Unavailable("redis timeout".to_string()))),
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
    ]
}

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--dump-openapi") {
        let (_, api) = studio_router().split_for_parts();
        println!("{}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }

    let config = hydrate_and_validate_config("factory-control").await?;
    if config.app_env == "production" || config.is_production() {
        anyhow::bail!("factory-control is disabled when APP_ENV=production");
    }

    let service_name = resolve_service_name(&config);
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    let config = Arc::new(config);
    let db = DbPool::connect(&config).await?;
    let redis = RedisPool::connect(&config)?;
    let http = HttpClientPool::build(&config)?;
    let cache: Arc<dyn CacheStore> = Arc::new(PooledRedisCache::new(redis, service_name.clone()));
    let queue = QueuePool::connect(&config).await?;
    let publisher = JetStreamPublisher::new(queue);
    let notifier = build_notifier(&config, http.clone());
    let async_pool = AsyncTaskPool::new(config.async_pool_max_concurrency);
    let job_store = Arc::new(SeaOrmJobStore::new(db.clone()));
    let jobs = JobEngine::new(job_store, Arc::new(JobRegistry::new()), async_pool);

    let auth: Arc<dyn AuthProvider> = Arc::new(SingleOwnerAuth::from_config(&config));
    let auth_mw_state = AuthMiddlewareState {
        auth,
        revocation_cache: Some(Arc::clone(&cache)),
    };
    let llm: Option<Arc<dyn LlmClient>> = if config
        .llm_provider
        .trim()
        .eq_ignore_ascii_case("memory")
    {
        None
    } else {
        match build_llm_client(&config, http.clone()) {
            Ok(client) => Some(client),
            Err(err) => {
                tracing::warn!(error = %err, "LLM client init failed at startup; using deterministic fallback");
                None
            }
        }
    };
    let state = StudioState {
        workspace_dir: PathBuf::from(&config.factory_workspace_dir),
        config: Arc::clone(&config),
        service_name: service_name.clone(),
        db,
        cache,
        events: Arc::new(publisher),
        jobs,
        http,
        llm,
        notifier,
        apply_lock: Arc::new(Mutex::new(())),
        metrics: _log_guard.metrics.clone(),
    };

    let (router, mut api) = studio_router().split_for_parts();
    api.info.title = format!("{} — {}", config.project_name, service_name);
    let openapi_json = Arc::new(api);
    let protected = router.layer(middleware::from_fn_with_state(
        auth_mw_state,
        require_auth_with_revocation,
    ));
    let app: Router = protected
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
        .with_state(state);
    let server_timeout = Duration::from_secs(
        config
            .http_server_timeout_secs
            .max(config.llm_request_timeout_secs.saturating_add(5)),
    );
    let app = app_http::observe_router_with_timeout(app, service_name.clone(), server_timeout);

    let listener = TcpListener::bind(&config.factory_control_bind).await?;
    tracing::info!(
        bind = %config.factory_control_bind,
        allow_write = config.factory_allow_write,
        "factory-control listening (non-production only)"
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(app_http::shutdown_signal(service_name))
        .await?;
    Ok(())
}

async fn healthz(State(state): State<StudioState>) -> impl IntoResponse {
    Json(HealthStatus {
        service: state.service_name.clone(),
        status: "ok".to_string(),
        checks: Vec::new(),
    })
}

async fn readyz(State(state): State<StudioState>) -> impl IntoResponse {
    let checks = dependency_statuses(&state).await;
    let all_ok = checks.iter().all(|c| c.ok);
    let code = if all_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        Json(HealthStatus {
            service: state.service_name.clone(),
            status: if all_ok { "ok" } else { "degraded" }.to_string(),
            checks,
        }),
    )
}

async fn metrics_handler(State(state): State<StudioState>) -> impl IntoResponse {
    render_metrics(&state.metrics)
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/doctor",
    responses((status = 200, description = "Plain-English workspace and dependency doctor checklist", body = StudioDoctorDto))
)]
async fn get_doctor(State(state): State<StudioState>) -> Result<Json<StudioDoctorDto>, ApiError> {
    let deps = dependency_statuses(&state).await;
    let workspace = state.workspace_dir.clone();
    let allow_write = state.config.factory_allow_write;
    let doctor =
        tokio::task::spawn_blocking(move || build_studio_doctor(&workspace, allow_write, &deps))
            .await
            .map_err(|e| AppError::Internal(format!("doctor task failed: {e}")))?;
    Ok(Json(doctor))
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/status",
    responses((status = 200, description = "Control plane status and health summary", body = StudioStatusDto))
)]
async fn get_status(State(state): State<StudioState>) -> Json<StudioStatusDto> {
    let dependencies = dependency_statuses(&state).await;
    let unhealthy: Vec<&str> = dependencies
        .iter()
        .filter(|d| !d.ok)
        .map(|d| d.name.as_str())
        .collect();
    let plain_summary = if unhealthy.is_empty() {
        "All core services are healthy and Factory Studio is connected.".to_string()
    } else {
        format!("Attention needed on: {}.", unhealthy.join(", "))
    };
    Json(StudioStatusDto {
        project_name: state.config.project_name.clone(),
        service_name: state.service_name.clone(),
        environment: state.config.app_env.clone(),
        workspace_dir: state.workspace_dir.display().to_string(),
        allow_write: state.config.factory_allow_write,
        llm_provider: state.config.llm_provider.clone(),
        llm_model: state.config.llm_model.clone(),
        notify_channel: notify_channel_name(&state.config),
        dependencies,
        plain_summary,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/blueprints",
    responses((status = 200, description = "Pre-built FeatureSpec blueprints", body = Vec<BlueprintDto>))
)]
async fn list_blueprints(
    State(state): State<StudioState>,
) -> Result<Json<Vec<BlueprintDto>>, ApiError> {
    let workspace = state.workspace_dir.clone();
    let bps = tokio::task::spawn_blocking(move || discover_blueprints(&workspace))
        .await
        .map_err(|e| AppError::Internal(format!("list blueprints task failed: {e}")))?;
    Ok(Json(bps))
}

#[utoipa::path(
    post,
    path = "/api/v1/studio/specs/draft",
    request_body = SpecDraftRequest,
    responses(
        (status = 200, description = "Drafted FeatureSpec YAML from plain English", body = SpecDraftResponse),
        (status = 400, description = "Empty prompt", body = ErrorBody)
    )
)]
async fn draft_spec(
    State(state): State<StudioState>,
    Json(req): Json<SpecDraftRequest>,
) -> Result<Json<SpecDraftResponse>, ApiError> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err(ApiError::new(AppError::Validation(
            "prompt must not be empty".to_string(),
        )));
    }

    let mut warnings = Vec::new();
    let provider_cfg = state.config.llm_provider.trim().to_ascii_lowercase();
    if provider_cfg != "memory" {
        if let Some(client) = state.llm.as_ref() {
            let llm_prompt = format!(
                "Return ONLY valid FeatureSpec YAML (version: 1, lowercase snake_case entity, \
                 fields with types from string/text/i64/f64/bool/uuid/date/timestamp/json, \
                 api/ui blocks) for this personal app request:\n{prompt}"
            );
            match client.complete(&llm_prompt).await {
                Ok(resp) => {
                    let yaml = extract_yaml_block(&resp.content);
                    match xtask::spec::parse_spec_yaml(&yaml)
                        .and_then(|s| xtask::spec::validate_spec(&s))
                    {
                        Ok(spec_warnings) => {
                            return Ok(Json(SpecDraftResponse {
                                yaml,
                                valid: true,
                                provider: resp.provider,
                                model: resp.model,
                                used_fallback: false,
                                warnings: spec_warnings,
                                errors: Vec::new(),
                            }));
                        }
                        Err(err) => {
                            warnings.push(format!(
                                "LLM output failed spec validation ({err}); used deterministic fallback."
                            ));
                        }
                    }
                }
                Err(err) => {
                    warnings.push(format!(
                        "LLM provider '{}' unavailable ({}); used deterministic fallback.",
                        client.provider_name(),
                        err.public_message()
                    ));
                }
            }
        } else {
            warnings.push(
                "LLM client was unavailable at startup; used deterministic fallback.".to_string(),
            );
        }
    } else {
        warnings.push(
            "LLM_PROVIDER is set to 'memory'; used offline deterministic spec drafter.".to_string(),
        );
    }

    let yaml = draft_spec_deterministic(prompt);
    let validation = xtask::spec::parse_spec_yaml(&yaml).and_then(|s| {
        let w = xtask::spec::validate_spec(&s)?;
        Ok(w)
    });
    match validation {
        Ok(mut spec_warnings) => {
            warnings.append(&mut spec_warnings);
            Ok(Json(SpecDraftResponse {
                yaml,
                valid: true,
                provider: "deterministic".to_string(),
                model: "heuristic-v1".to_string(),
                used_fallback: true,
                warnings,
                errors: Vec::new(),
            }))
        }
        Err(err) => Ok(Json(SpecDraftResponse {
            yaml,
            valid: false,
            provider: "deterministic".to_string(),
            model: "heuristic-v1".to_string(),
            used_fallback: true,
            warnings,
            errors: vec![err.to_string()],
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/studio/specs/preview",
    request_body = SpecPreviewRequest,
    responses((status = 200, description = "Validation and dry-run compilation preview", body = SpecPreviewResponse))
)]
async fn preview_spec(
    State(state): State<StudioState>,
    Json(req): Json<SpecPreviewRequest>,
) -> Result<Json<SpecPreviewResponse>, ApiError> {
    let workspace = state.workspace_dir.clone();
    let res = tokio::task::spawn_blocking(move || preview_spec_yaml(&workspace, &req))
        .await
        .map_err(|e| AppError::Internal(format!("preview spec task failed: {e}")))?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/v1/studio/specs/apply",
    request_body = SpecApplyRequest,
    responses(
        (status = 200, description = "FeatureSpec compiled into workspace", body = SpecApplyResponse),
        (status = 403, description = "Workspace writes disabled", body = ErrorBody),
        (status = 400, description = "Invalid spec", body = ErrorBody)
    )
)]
async fn apply_spec(
    State(state): State<StudioState>,
    Json(req): Json<SpecApplyRequest>,
) -> Result<Json<SpecApplyResponse>, ApiError> {
    let _guard = state.apply_lock.lock().await;
    let workspace = state.workspace_dir.clone();
    let allow_write = state.config.factory_allow_write;
    let res = tokio::task::spawn_blocking(move || apply_spec_yaml(&workspace, allow_write, &req))
        .await
        .map_err(|e| AppError::Internal(format!("apply spec task failed: {e}")))??;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/v1/studio/specs/uncompile",
    request_body = SpecApplyRequest,
    responses(
        (status = 200, description = "FeatureSpec uncompiled from workspace", body = SpecApplyResponse),
        (status = 403, description = "Workspace writes disabled", body = ErrorBody),
        (status = 400, description = "Invalid spec", body = ErrorBody)
    )
)]
async fn uncompile_spec(
    State(state): State<StudioState>,
    Json(req): Json<SpecApplyRequest>,
) -> Result<Json<SpecApplyResponse>, ApiError> {
    let _guard = state.apply_lock.lock().await;
    let workspace = state.workspace_dir.clone();
    let allow_write = state.config.factory_allow_write;
    let res =
        tokio::task::spawn_blocking(move || uncompile_spec_yaml(&workspace, allow_write, &req))
            .await
            .map_err(|e| AppError::Internal(format!("uncompile spec task failed: {e}")))??;
    Ok(Json(res))
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/timemachine",
    responses((status = 200, description = "Snapshots, backups, and worktree transactions", body = TimeMachineDto))
)]
async fn get_timemachine(
    State(state): State<StudioState>,
) -> Result<Json<TimeMachineDto>, ApiError> {
    let workspace = state.workspace_dir.clone();
    let tm = tokio::task::spawn_blocking(move || scan_timemachine(&workspace))
        .await
        .map_err(|e| AppError::Internal(format!("timemachine task failed: {e}")))?;
    Ok(Json(tm))
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/health/incidents",
    responses((status = 200, description = "Plain-English health and job incident report", body = IncidentsResponse))
)]
async fn get_incidents(State(state): State<StudioState>) -> Json<IncidentsResponse> {
    let mut deps = dependency_statuses(&state).await;
    let jobs = match state.jobs.list(200).await {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(error = %err, "failed to load jobs for incident report");
            deps.push(DependencyStatus {
                name: "jobs".to_string(),
                ok: false,
                detail: Some(err.public_message()),
            });
            Vec::new()
        }
    };
    Json(translate_incidents(&deps, &jobs))
}

#[utoipa::path(
    post,
    path = "/api/v1/studio/self-heal",
    request_body = SelfHealRequest,
    responses(
        (status = 200, description = "Self-heal action executed", body = SelfHealResponse),
        (status = 400, description = "Unsupported action or missing target", body = ErrorBody)
    )
)]
async fn run_self_heal(
    State(state): State<StudioState>,
    Json(req): Json<SelfHealRequest>,
) -> Result<Json<SelfHealResponse>, ApiError> {
    let message = match req.action.as_str() {
        "recover_stale_jobs" => {
            let recovered = state.jobs.recover_stale(Duration::from_secs(300)).await?;
            format!("Recovered {recovered} stale running job(s) back to pending.")
        }
        "retry_job" => {
            let raw_id = req.target_id.as_deref().ok_or_else(|| {
                AppError::Validation("target_id is required for retry_job".to_string())
            })?;
            let id = Uuid::parse_str(raw_id)
                .map_err(|e| AppError::Validation(format!("invalid job UUID: {e}")))?;
            let backend = state.db.conn().get_database_backend();
            let res = state
                .db
                .conn()
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    "UPDATE background_jobs \
                     SET status = 'pending', attempts = 0, cancel_requested = FALSE, \
                         last_error = NULL, next_run_at = NOW(), updated_at = NOW() \
                     WHERE id = $1 AND status IN ('failed', 'cancelled')",
                    [id.into()],
                ))
                .await
                .map_err(|e| AppError::Database(format!("retry job failed: {e}")))?;
            if res.rows_affected() > 0 {
                format!("Re-queued job {id} for immediate execution.")
            } else {
                format!("Job {id} was not in a failed or cancelled state.")
            }
        }
        "cancel_job" => {
            let raw_id = req.target_id.as_deref().ok_or_else(|| {
                AppError::Validation("target_id is required for cancel_job".to_string())
            })?;
            let id = Uuid::parse_str(raw_id)
                .map_err(|e| AppError::Validation(format!("invalid job UUID: {e}")))?;
            let cancelled = state.jobs.cancel(id).await?;
            if cancelled {
                format!("Requested cancellation for job {id}.")
            } else {
                format!("Job {id} was already finished or not found.")
            }
        }
        "test_notification" => {
            state
                .notifier
                .send(&Notification {
                    title: format!("[{}] Factory Studio test", state.config.project_name),
                    message: "Test notification triggered from Factory Studio.".to_string(),
                    severity: NotifySeverity::Info,
                })
                .await?;
            format!(
                "Sent test notification via '{}' channel.",
                notify_channel_name(&state.config)
            )
        }
        "test_llm" => {
            let client = match state.llm.as_ref() {
                Some(c) => Arc::clone(c),
                None => build_llm_client(&state.config, state.http.clone())?,
            };
            if client.provider_name() == "memory" || client.provider_name() == "ollama" {
                match client.complete("Reply with OK").await {
                    Ok(resp) => format!(
                        "LLM '{}' ({}) responded: {}",
                        resp.provider,
                        resp.model,
                        resp.content.chars().take(60).collect::<String>()
                    ),
                    Err(err) => format!(
                        "LLM '{}' config is valid, but endpoint was unreachable: {}",
                        client.provider_name(),
                        err.public_message()
                    ),
                }
            } else {
                format!(
                    "LLM '{}' ({}) client config validated (skipped live paid/cloud call).",
                    client.provider_name(),
                    client.default_model()
                )
            }
        }
        "create_snapshot" => {
            let _guard = state.apply_lock.lock().await;
            let workspace = state.workspace_dir.clone();
            let allow_write = state.config.factory_allow_write;
            let snap =
                tokio::task::spawn_blocking(move || create_snapshot_tag(&workspace, allow_write))
                    .await
                    .map_err(|e| AppError::Internal(format!("snapshot task failed: {e}")))??;
            format!(
                "Created snapshot tag '{}' at commit {}.",
                snap.tag, snap.commit
            )
        }
        other => {
            return Err(ApiError::new(AppError::Validation(format!(
                "unknown self-heal action '{other}'"
            ))));
        }
    };

    Ok(Json(SelfHealResponse {
        ok: true,
        action: req.action,
        message,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/studio/integrations",
    responses((status = 200, description = "Redacted vault and integrations status", body = IntegrationsDto))
)]
async fn get_integrations(State(state): State<StudioState>) -> Json<IntegrationsDto> {
    let openbao_healthy = check_openbao_health(
        &state.http,
        &state.config.openbao_addr,
        state.config.is_production(),
    )
    .await
    .is_ok();
    Json(IntegrationsDto {
        openbao_addr: state.config.openbao_addr.clone(),
        openbao_healthy,
        openbao_hydrate: state.config.openbao_hydrate,
        llm_provider: state.config.llm_provider.clone(),
        llm_base_url: state.config.llm_base_url.clone(),
        llm_model: state.config.llm_model.clone(),
        llm_api_key_configured: state
            .config
            .llm_api_key
            .as_ref()
            .is_some_and(|k| !k.expose().trim().is_empty()),
        llm_rate_limit_rpm: state.config.llm_rate_limit_rpm,
        notify_ntfy_configured: state
            .config
            .notify_ntfy_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        notify_webhook_configured: state
            .config
            .notify_webhook_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        notify_webhook_secret_configured: state
            .config
            .notify_webhook_secret
            .as_ref()
            .is_some_and(|k| !k.expose().trim().is_empty()),
        storage_local_dir: state.config.storage_local_dir.clone(),
    })
}
