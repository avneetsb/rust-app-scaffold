//! `ml-service`: dedicated OpenAPI 3.1 microservice for pure-Rust ML embedding & similarity flows.

use app_auth::{AuthProvider, SingleOwnerAuth, require_auth};
use app_config::AppConfig;
use app_http::{ApiError, ErrorBody, HealthStatus, render_metrics};
use app_ml::{MlFlowRequest, ModelRegistry, cosine_similarity};
use app_pools::{AsyncTaskPool, HttpClientPool};
use app_secrets::{OpenBaoClient, hydrate_config_secrets};
use axum::{Json, Router, extract::State, middleware, response::IntoResponse, routing::get};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

#[derive(Clone)]
struct MlState {
    service_name: String,
    default_model: String,
    registry: Arc<ModelRegistry>,
    async_pool: AsyncTaskPool,
    metrics: PrometheusHandle,
}

#[derive(Debug, Serialize, ToSchema)]
struct ModelsResponse {
    models: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct EmbedRequest {
    model: Option<String>,
    text: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct EmbedResponse {
    model: String,
    dimension: usize,
    embedding: Vec<f32>,
}

#[derive(Debug, Deserialize, ToSchema)]
struct SimilarityRequest {
    a: Vec<f32>,
    b: Vec<f32>,
}

#[derive(Debug, Serialize, ToSchema)]
struct SimilarityResponse {
    cosine_similarity: f32,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Enterprise Rust Platform — ML Service",
        version = "0.1.0",
        description = "OpenAPI 3.1 contract for modular pure-Rust ML flows."
    ),
    components(schemas(
        ModelsResponse,
        EmbedRequest,
        EmbedResponse,
        SimilarityRequest,
        SimilarityResponse,
        ErrorBody,
        HealthStatus
    ))
)]
struct MlApiDoc;

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--dump-openapi") {
        let (_, api) = OpenApiRouter::<MlState>::with_openapi(MlApiDoc::openapi())
            .routes(routes!(list_models))
            .routes(routes!(embed_text))
            .routes(routes!(compute_similarity))
            .split_for_parts();
        println!("{}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }
    let mut config = AppConfig::from_env()?;
    let service_name = if config.service_name == "app" {
        config.ml_service_name.clone()
    } else {
        config.service_name.clone()
    };
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    if config.openbao_hydrate {
        let http = HttpClientPool::build(&config)?;
        let secrets = OpenBaoClient::new(&config, http);
        if let Err(err) = hydrate_config_secrets(&mut config, &secrets).await {
            tracing::warn!(error = %err, "openbao secret hydration failed in ml-service; continuing with env config");
        }
    }
    let config = Arc::new(config);

    let registry = Arc::new(ModelRegistry::with_baseline(
        config.ml_model_default.clone(),
        config.ml_embedding_dim,
    ));

    let state = MlState {
        service_name: service_name.clone(),
        default_model: config.ml_model_default.clone(),
        registry,
        async_pool: AsyncTaskPool::new(config.async_pool_max_concurrency),
        metrics: _log_guard.metrics.clone(),
    };

    let (router, mut api) = OpenApiRouter::with_openapi(MlApiDoc::openapi())
        .routes(routes!(list_models))
        .routes(routes!(embed_text))
        .routes(routes!(compute_similarity))
        .split_for_parts();
    api.info.title = format!("{} — {}", config.project_name, service_name);

    let auth: Arc<dyn AuthProvider> = Arc::new(SingleOwnerAuth::from_config(&config));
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
        .layer(middleware::from_fn_with_state(auth, require_auth))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    let app = app_http::observe_router(app, service_name.clone());

    let listener = TcpListener::bind(&config.ml_service_bind).await?;
    tracing::info!(bind = %config.ml_service_bind, "ml-service listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(app_http::shutdown_signal(service_name.clone()))
        .await?;
    Ok(())
}

async fn healthz(State(state): State<MlState>) -> impl IntoResponse {
    Json(HealthStatus {
        service: state.service_name.clone(),
        status: "ok".to_string(),
        checks: Vec::new(),
    })
}

async fn metrics_handler(State(state): State<MlState>) -> impl IntoResponse {
    render_metrics(&state.metrics)
}

#[utoipa::path(
    get,
    path = "/api/v1/models",
    responses((status = 200, description = "Registered ML models", body = ModelsResponse))
)]
async fn list_models(State(state): State<MlState>) -> Json<ModelsResponse> {
    Json(ModelsResponse {
        models: state.registry.list_models(),
    })
}

#[utoipa::path(
    post,
    path = "/api/v1/embed",
    request_body = EmbedRequest,
    responses(
        (status = 200, description = "Computed embedding vector", body = EmbedResponse),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn embed_text(
    State(state): State<MlState>,
    Json(req): Json<EmbedRequest>,
) -> Result<Json<EmbedResponse>, ApiError> {
    let model = req.model.unwrap_or_else(|| state.default_model.clone());
    let registry = Arc::clone(&state.registry);
    let out = state
        .async_pool
        .run_bounded(async move {
            registry.run(&MlFlowRequest {
                model,
                text: req.text,
            })
        })
        .await??;
    Ok(Json(EmbedResponse {
        model: out.model,
        dimension: out.dimension,
        embedding: out.embedding,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/similarity",
    request_body = SimilarityRequest,
    responses(
        (status = 200, description = "Cosine similarity score", body = SimilarityResponse),
        (status = 500, description = "Dimension mismatch", body = ErrorBody)
    )
)]
async fn compute_similarity(
    Json(req): Json<SimilarityRequest>,
) -> Result<Json<SimilarityResponse>, ApiError> {
    let score = cosine_similarity(&req.a, &req.b)?;
    Ok(Json(SimilarityResponse {
        cosine_similarity: score,
    }))
}
