//! **Scaffold Demo** — throwaway end-to-end showcase microservice exercising every platform layer.
//!
//! Safely delete this entire service anytime via `./scripts/remove-demo.sh`.

use app_auth::{AuthMiddlewareState, AuthProvider, SingleOwnerAuth, require_auth_with_revocation};
use app_cache::{CacheStore, PooledRedisCache, get_json, set_json};
use app_config::AppConfig;
use app_core::RequestContext;
use app_db::{ItemRepository, TelemetryRow, insert_telemetry_batch};
use app_events::{EventPublisher, JetStreamPublisher, publish_event, subjects};
use app_http::{ApiError, ErrorBody, HealthStatus, render_metrics};
use app_jobs::{
    JobContext, JobEngine, JobHandler, JobRecord, JobRegistry, JobRunRecord, JobSchedule, JobSpec,
    SeaOrmJobStore,
};
use app_ml::{MlFlowRequest, ModelRegistry, cosine_similarity};
use app_pools::{AsyncTaskPool, DbPool, HttpClientPool, QueuePool, RedisPool};
use app_secrets::OpenBaoClient;
use app_storage::{BlobStore, LocalFsBlobStore};
use async_trait::async_trait;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::get,
};
use chrono::Utc;
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(Clone)]
struct DemoState {
    config: Arc<AppConfig>,
    service_name: String,
    db: DbPool,
    items: ItemRepository,
    cache: Arc<dyn CacheStore>,
    events: Arc<dyn EventPublisher>,
    secrets: OpenBaoClient,
    storage: LocalFsBlobStore,
    ml: Arc<ModelRegistry>,
    jobs: JobEngine,
    async_pool: AsyncTaskPool,
    alert_active: Arc<AtomicBool>,
    metrics: PrometheusHandle,
}

struct LongTaskHandler;

#[async_trait]
impl JobHandler for LongTaskHandler {
    fn kind(&self) -> &str {
        "demo.long_task"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        payload: serde_json::Value,
    ) -> app_core::AppResult<serde_json::Value> {
        let steps = payload
            .get("steps")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(5)
            .clamp(1, 20);
        for i in 1..=steps {
            if ctx.is_cancelled().await? {
                return Err(app_core::AppError::Unavailable(
                    "job cancelled cooperatively".into(),
                ));
            }
            let pct = i16::try_from((i * 100) / steps).unwrap_or(100);
            ctx.report_progress(pct, format!("step {i}/{steps} completed"))
                .await?;
            tokio::time::sleep(Duration::from_millis(450)).await;
        }
        Ok(serde_json::json!({ "completed_steps": steps }))
    }
}

struct HeartbeatJobHandler {
    db: DbPool,
    service_name: String,
}

#[async_trait]
impl JobHandler for HeartbeatJobHandler {
    fn kind(&self) -> &str {
        "demo.scheduled_heartbeat"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        _payload: serde_json::Value,
    ) -> app_core::AppResult<serde_json::Value> {
        let row = TelemetryRow {
            id: Uuid::now_v7(),
            event_name: "demo.scheduled.heartbeat".to_string(),
            service: self.service_name.clone(),
            value: 1.0,
            tags: serde_json::json!({ "job_id": ctx.job_id, "attempt": ctx.attempt }),
            recorded_at: Utc::now(),
        };
        insert_telemetry_batch(&self.db, &[row]).await?;
        ctx.report_progress(100, "heartbeat recorded").await?;
        Ok(serde_json::json!({ "recorded": true }))
    }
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
    next_run_at: Option<chrono::DateTime<Utc>>,
    last_run_at: Option<chrono::DateTime<Utc>>,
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
    started_at: chrono::DateTime<Utc>,
    finished_at: Option<chrono::DateTime<Utc>>,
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

#[derive(Debug, Serialize, ToSchema)]
struct DemoStepResult {
    component: String,
    ok: bool,
    latency_ms: u64,
    detail: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct DemoE2eResponse {
    service: String,
    correlation_id: Uuid,
    all_passed: bool,
    total_ms: u64,
    steps: Vec<DemoStepResult>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct DemoAlertRequest {
    active: bool,
}

#[derive(Debug, Serialize, ToSchema)]
struct DemoAlertResponse {
    alert_name: String,
    active: bool,
    gauge_value: f64,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Scaffold Demo — Throwaway End-to-End Microservice",
        version = "0.1.0",
        description = "Demonstrates PostgreSQL, pgvector, Valkey cache, NATS JetStream, OpenBao, ML, Pools, Metrics & Tracing end-to-end. Remove via ./scripts/remove-demo.sh."
    ),
    components(schemas(
        DemoStepResult,
        DemoE2eResponse,
        DemoAlertRequest,
        DemoAlertResponse,
        CreateJobRequest,
        JobDto,
        JobRunDto,
        JobCancelResponse,
        ErrorBody,
        HealthStatus
    ))
)]
struct DemoApiDoc;

fn build_app(state: DemoState) -> Router {
    let (router, mut api) = OpenApiRouter::with_openapi(DemoApiDoc::openapi())
        .routes(routes!(run_e2e))
        .routes(routes!(get_alert_status, set_alert_status))
        .routes(routes!(list_jobs, create_job))
        .routes(routes!(cancel_job))
        .routes(routes!(list_job_runs))
        .split_for_parts();
    api.info.title = format!(
        "{} — {} (Scaffold Demo)",
        state.config.project_name, state.service_name
    );

    let auth: Arc<dyn AuthProvider> = Arc::new(SingleOwnerAuth::from_config(&state.config));
    let auth_mw_state = AuthMiddlewareState {
        auth,
        revocation_cache: Some(Arc::clone(&state.cache)),
    };
    let svc_name = state.service_name.clone();
    let timeout = std::time::Duration::from_secs(state.config.http_server_timeout_secs);
    let openapi_json = Arc::new(api);
    let app: Router = router
        .route("/healthz", get(healthz))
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

    app_http::observe_router_with_timeout(app, svc_name, timeout)
}

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--dump-openapi") {
        let (_, api) = OpenApiRouter::<DemoState>::with_openapi(DemoApiDoc::openapi())
            .routes(routes!(run_e2e))
            .routes(routes!(get_alert_status, set_alert_status))
            .routes(routes!(list_jobs, create_job))
            .routes(routes!(cancel_job))
            .routes(routes!(list_job_runs))
            .split_for_parts();
        println!("{}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }
    let config = app_http::hydrate_and_validate_config("scaffold-demo").await?;
    let service_name = config.service_name.clone();
    let bind = config.scaffold_demo_bind.clone();
    let _log_guard = app_telemetry::init(&service_name, &config)?;
    let config = Arc::new(config);

    let db = DbPool::connect(&config).await?;
    let redis = RedisPool::connect(&config)?;
    let http = HttpClientPool::build(&config)?;
    let queue = QueuePool::connect(&config).await?;
    let publisher = JetStreamPublisher::new(queue);
    publisher.ensure_stream(&config.nats_stream_name).await?;

    let async_pool = AsyncTaskPool::new(config.async_pool_max_concurrency);
    let mut job_registry = JobRegistry::new();
    job_registry.register(Arc::new(LongTaskHandler));
    job_registry.register(Arc::new(HeartbeatJobHandler {
        db: db.clone(),
        service_name: service_name.clone(),
    }));
    let job_store = Arc::new(SeaOrmJobStore::new(db.clone()));
    let jobs = JobEngine::new(job_store, Arc::new(job_registry), async_pool.clone());
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let scheduler_handle = jobs.clone().spawn_scheduler(
        Duration::from_secs(1),
        10,
        Duration::from_secs(300),
        shutdown_rx,
    );

    let storage = LocalFsBlobStore::new(&config.storage_local_dir);
    let state = DemoState {
        items: ItemRepository::new(db.clone()),
        db,
        cache: Arc::new(PooledRedisCache::new(redis, service_name.clone())),
        events: Arc::new(publisher),
        secrets: OpenBaoClient::new(&config, http),
        storage,
        ml: Arc::new(ModelRegistry::with_baseline(
            config.ml_model_default.clone(),
            config.ml_embedding_dim,
        )),
        jobs,
        async_pool,
        alert_active: Arc::new(AtomicBool::new(false)),
        metrics: _log_guard.metrics.clone(),
        service_name: service_name.clone(),
        config: Arc::clone(&config),
    };

    metrics::gauge!("scaffold_demo_alert_active").set(0.0);

    let app = build_app(state);

    let listener = TcpListener::bind(&bind).await?;
    tracing::info!(service = %service_name, bind = %bind, "Scaffold Demo listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(app_http::shutdown_signal(service_name.clone()))
        .await?;
    let _ = shutdown_tx.send(true);
    let _ = scheduler_handle.await;
    Ok(())
}

async fn healthz(State(state): State<DemoState>) -> impl IntoResponse {
    Json(HealthStatus {
        service: state.service_name.clone(),
        status: "ok".to_string(),
        checks: Vec::new(),
    })
}

async fn metrics_handler(State(state): State<DemoState>) -> impl IntoResponse {
    render_metrics(&state.metrics)
}

#[utoipa::path(
    post,
    path = "/api/v1/demo/run-e2e",
    responses((status = 200, description = "Full end-to-end component verification report", body = DemoE2eResponse))
)]
async fn run_e2e(State(state): State<DemoState>) -> Result<Json<DemoE2eResponse>, ApiError> {
    let total_start = Instant::now();
    let ctx = RequestContext::new(&state.service_name);
    let mut steps = Vec::with_capacity(7);

    // 1. OpenBao secret manager health
    let t = Instant::now();
    let secret_res = state.secrets.health().await;
    steps.push(DemoStepResult {
        component: "openbao-secrets".to_string(),
        ok: secret_res.is_ok(),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match secret_res {
            Ok(()) => "OpenBao /v1/sys/health reachable via HttpClientPool".to_string(),
            Err(e) => e.public_message(),
        },
    });

    // 2. Bounded AsyncTaskPool + PostgreSQL OLTP create -> read -> delete
    let t = Instant::now();
    let db_res = state
        .async_pool
        .run_bounded(async {
            let created = state
                .items
                .create(
                    format!("demo-{}", &ctx.correlation_id.to_string()[..8]),
                    "Scaffold Demo ephemeral E2E verification item".to_string(),
                    serde_json::json!({ "demo": true, "correlation_id": ctx.correlation_id }),
                )
                .await?;
            let fetched = state.items.find_by_id(created.id).await?;
            let _ = state.items.delete(created.id).await?;
            Ok::<_, app_core::AppError>((created.id, fetched.is_some()))
        })
        .await;
    steps.push(match db_res {
        Ok(Ok((id, found))) => DemoStepResult {
            component: "postgres-oltp+async-pool".to_string(),
            ok: found,
            latency_ms: t.elapsed().as_millis() as u64,
            detail: format!("created, read ({found}), and cleaned item {id}"),
        },
        Ok(Err(e)) | Err(e) => DemoStepResult {
            component: "postgres-oltp+async-pool".to_string(),
            ok: false,
            latency_ms: t.elapsed().as_millis() as u64,
            detail: e.public_message(),
        },
    });

    // 3. Time-series telemetry write
    let t = Instant::now();
    let ts_row = TelemetryRow {
        id: Uuid::now_v7(),
        event_name: "scaffold.demo.e2e".to_string(),
        service: state.service_name.clone(),
        value: 1.0,
        tags: serde_json::json!({ "correlation_id": ctx.correlation_id }),
        recorded_at: Utc::now(),
    };
    let ts_res = insert_telemetry_batch(&state.db, &[ts_row]).await;
    steps.push(DemoStepResult {
        component: "postgres-timeseries".to_string(),
        ok: ts_res.is_ok(),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match ts_res {
            Ok(n) => format!("inserted {n} row into partitioned telemetry_events"),
            Err(e) => e.public_message(),
        },
    });

    // 4. Valkey / Redis pooled cache round-trip
    let t = Instant::now();
    let cache_key = format!("e2e:{}", ctx.correlation_id);
    let cache_res = async {
        set_json(
            state.cache.as_ref(),
            &cache_key,
            &serde_json::json!({"ok": true}),
            30,
        )
        .await?;
        let hit: Option<serde_json::Value> = get_json(state.cache.as_ref(), &cache_key).await?;
        let _ = state.cache.del(&cache_key).await;
        Ok::<_, app_core::AppError>(hit.is_some())
    }
    .await;
    steps.push(DemoStepResult {
        component: "valkey-redis-cache".to_string(),
        ok: matches!(cache_res, Ok(true)),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match cache_res {
            Ok(hit) => format!("set -> hit({hit}) -> del completed"),
            Err(e) => e.public_message(),
        },
    });

    // 5. NATS JetStream publish
    let t = Instant::now();
    let ev_res = publish_event(
        state.events.as_ref(),
        subjects::ITEM_CREATED,
        ctx.correlation_id,
        serde_json::json!({ "source": "scaffold-demo" }),
    )
    .await;
    steps.push(DemoStepResult {
        component: "nats-jetstream".to_string(),
        ok: ev_res.is_ok(),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match ev_res {
            Ok(ev_id) => format!("published event {ev_id} to {}", subjects::ITEM_CREATED),
            Err(e) => e.public_message(),
        },
    });

    // 6. Pure-Rust ML embedding & cosine similarity flow
    let t = Instant::now();
    let ml_res = (|| {
        let model = state.config.ml_model_default.clone();
        let a = state.ml.run(&MlFlowRequest {
            model: model.clone(),
            text: "rust docker observability prometheus tempo".to_string(),
        })?;
        let b = state.ml.run(&MlFlowRequest {
            model,
            text: "pure rust containerized tracing grafana".to_string(),
        })?;
        let sim = cosine_similarity(&a.embedding, &b.embedding)?;
        Ok::<_, app_core::AppError>((a.dimension, sim))
    })();
    steps.push(DemoStepResult {
        component: "app-ml-flow".to_string(),
        ok: ml_res.is_ok(),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match ml_res {
            Ok((dim, sim)) => format!("dim={dim}, cosine_similarity={sim:.4}"),
            Err(e) => e.public_message(),
        },
    });

    // 7. Local-volume BlobStore round-trip (put -> get -> delete)
    let t = Instant::now();
    let blob_key = format!("e2e/{}.txt", ctx.correlation_id);
    let payload_bytes = format!("scaffold-demo-{}", ctx.correlation_id).into_bytes();
    let blob_res = async {
        state.storage.put(&blob_key, payload_bytes.clone()).await?;
        let fetched = state.storage.get(&blob_key).await?;
        let deleted = state.storage.delete(&blob_key).await?;
        Ok::<_, app_core::AppError>(fetched.as_deref() == Some(payload_bytes.as_slice()) && deleted)
    }
    .await;
    steps.push(DemoStepResult {
        component: "local-blob-storage".to_string(),
        ok: matches!(blob_res, Ok(true)),
        latency_ms: t.elapsed().as_millis() as u64,
        detail: match blob_res {
            Ok(ok) => format!(
                "put -> get match -> delete ({ok}) on {}",
                state.config.storage_local_dir
            ),
            Err(e) => e.public_message(),
        },
    });

    let all_passed = steps.iter().all(|s| s.ok);
    metrics::counter!("scaffold_demo_e2e_runs_total", "result" => if all_passed { "ok" } else { "fail" }).increment(1);

    Ok(Json(DemoE2eResponse {
        service: state.service_name.clone(),
        correlation_id: ctx.correlation_id,
        all_passed,
        total_ms: total_start.elapsed().as_millis() as u64,
        steps,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/demo/alert",
    responses((status = 200, description = "Current demo alert state", body = DemoAlertResponse))
)]
async fn get_alert_status(State(state): State<DemoState>) -> Json<DemoAlertResponse> {
    let active = state.alert_active.load(Ordering::Relaxed);
    Json(DemoAlertResponse {
        alert_name: "ScaffoldDemoAlertTriggered".to_string(),
        active,
        gauge_value: if active { 1.0 } else { 0.0 },
    })
}

#[utoipa::path(
    post,
    path = "/api/v1/demo/alert",
    request_body = DemoAlertRequest,
    responses((status = 200, description = "Toggle provisional demo alert gauge", body = DemoAlertResponse))
)]
async fn set_alert_status(
    State(state): State<DemoState>,
    Json(req): Json<DemoAlertRequest>,
) -> Json<DemoAlertResponse> {
    state.alert_active.store(req.active, Ordering::Relaxed);
    let val = if req.active { 1.0 } else { 0.0 };
    metrics::gauge!("scaffold_demo_alert_active").set(val);
    tracing::warn!(
        active = req.active,
        "Scaffold Demo provisional alert toggled"
    );
    Json(DemoAlertResponse {
        alert_name: "ScaffoldDemoAlertTriggered".to_string(),
        active: req.active,
        gauge_value: val,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/demo/jobs",
    responses((status = 200, description = "Recent background and scheduled jobs", body = Vec<JobDto>))
)]
async fn list_jobs(State(state): State<DemoState>) -> Result<Json<Vec<JobDto>>, ApiError> {
    let items = state.jobs.list(50).await?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/demo/jobs",
    request_body = CreateJobRequest,
    responses(
        (status = 201, description = "Enqueued background/scheduled job", body = JobDto),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn create_job(
    State(state): State<DemoState>,
    Json(req): Json<CreateJobRequest>,
) -> Result<(StatusCode, Json<JobDto>), ApiError> {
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
        .jobs
        .enqueue(JobSpec {
            name: req.name,
            kind: req.kind,
            schedule,
            payload,
            max_attempts: req.max_attempts.clamp(1, 20),
        })
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

#[utoipa::path(
    post,
    path = "/api/v1/demo/jobs/{id}/cancel",
    params(("id" = Uuid, Path, description = "Job UUID")),
    responses((status = 200, description = "Cancellation request result", body = JobCancelResponse))
)]
async fn cancel_job(
    State(state): State<DemoState>,
    Path(id): Path<Uuid>,
) -> Result<Json<JobCancelResponse>, ApiError> {
    let cancelled = state.jobs.cancel(id).await?;
    Ok(Json(JobCancelResponse { id, cancelled }))
}

#[utoipa::path(
    get,
    path = "/api/v1/demo/jobs/{id}/runs",
    params(("id" = Uuid, Path, description = "Job UUID")),
    responses((status = 200, description = "Job execution run history", body = Vec<JobRunDto>))
)]
async fn list_job_runs(
    State(state): State<DemoState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<JobRunDto>>, ApiError> {
    let runs = state.jobs.runs(id, 20).await?;
    Ok(Json(runs.into_iter().map(Into::into).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_cache::InMemoryCache;
    use app_events::RecordingPublisher;
    use app_jobs::InMemoryJobStore;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use metrics_exporter_prometheus::PrometheusBuilder;
    use tower::ServiceExt as _;

    fn test_app() -> (Router, Arc<AppConfig>) {
        let mut cfg = AppConfig::for_tests();
        cfg.service_name = "scaffold-demo".to_string();
        let cfg = Arc::new(cfg);
        let db = DbPool::disconnected_for_tests();
        let http = HttpClientPool::build(&cfg).expect("http pool");
        let async_pool = AsyncTaskPool::new(4);
        let job_store = Arc::new(InMemoryJobStore::default());
        let mut job_registry = JobRegistry::new();
        job_registry.register(Arc::new(LongTaskHandler));
        let jobs = JobEngine::new(job_store, Arc::new(job_registry), async_pool.clone());
        let recorder = PrometheusBuilder::new().build_recorder();
        let state = DemoState {
            items: ItemRepository::new(db.clone()),
            db,
            cache: Arc::new(InMemoryCache::default()),
            events: Arc::new(RecordingPublisher::default()),
            secrets: OpenBaoClient::new(&cfg, http),
            storage: LocalFsBlobStore::new(std::env::temp_dir().join("scaffold-demo-test-blobs")),
            ml: Arc::new(ModelRegistry::with_baseline(
                cfg.ml_model_default.clone(),
                cfg.ml_embedding_dim,
            )),
            jobs,
            async_pool,
            alert_active: Arc::new(AtomicBool::new(false)),
            metrics: recorder.handle(),
            service_name: cfg.service_name.clone(),
            config: Arc::clone(&cfg),
        };
        (build_app(state), cfg)
    }

    async fn read_json(resp: axum::response::Response) -> serde_json::Value {
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .expect("body bytes");
        serde_json::from_slice(&bytes).expect("valid json")
    }

    #[tokio::test]
    async fn demo_healthz_openapi_and_auth_enforcement() {
        let (app, _) = test_app();
        let h = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(h.status(), StatusCode::OK);

        let o = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/openapi.json")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(o.status(), StatusCode::OK);
        let doc = read_json(o).await;
        assert!(doc["paths"].get("/api/v1/demo/alert").is_some());
        assert!(doc["paths"].get("/api/v1/demo/jobs").is_some());

        let unauth = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/demo/alert")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn demo_alert_toggle_round_trip() {
        let (app, cfg) = test_app();
        let api_key = cfg.owner_api_key.expose().to_string();

        let g1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/demo/alert")
                    .header("x-api-key", &api_key)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(g1.status(), StatusCode::OK);
        assert_eq!(read_json(g1).await["active"], false);

        let p_on = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/demo/alert")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"active":true}"#))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(p_on.status(), StatusCode::OK);
        assert_eq!(read_json(p_on).await["active"], true);

        let p_off = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/demo/alert")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"active":false}"#))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(p_off.status(), StatusCode::OK);
        assert_eq!(read_json(p_off).await["active"], false);
    }

    #[tokio::test]
    async fn demo_jobs_enqueue_list_and_cancel() {
        let (app, cfg) = test_app();
        let api_key = cfg.owner_api_key.expose().to_string();

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/demo/jobs")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"name":"smoke","kind":"demo.long_task","schedule_type":"once"}"#,
                    ))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(created.status(), StatusCode::CREATED);
        let job_id = read_json(created).await["id"]
            .as_str()
            .expect("uuid")
            .to_string();

        let listed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/demo/jobs")
                    .header("x-api-key", &api_key)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(listed.status(), StatusCode::OK);
        let arr = read_json(listed).await;
        assert!(
            arr.as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["id"].as_str() == Some(&job_id)))
        );

        let cancelled = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/demo/jobs/{job_id}/cancel"))
                    .header("x-api-key", &api_key)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(cancelled.status(), StatusCode::OK);
        assert_eq!(read_json(cancelled).await["cancelled"], true);
    }
}
