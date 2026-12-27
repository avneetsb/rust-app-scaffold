//! `ml-service`: dedicated OpenAPI 3.1 microservice for pure-Rust ML embedding & similarity flows.

use app_auth::{AuthMiddlewareState, AuthProvider, SingleOwnerAuth, require_auth_with_revocation};
use app_cache::{CacheStore, PooledRedisCache};
use app_http::{ApiError, ErrorBody, HealthStatus, hydrate_and_validate_config, render_metrics};
use app_ml::{MlFlowRequest, ModelRegistry, cosine_similarity};
use app_pools::{AsyncTaskPool, RedisPool};
use axum::{Json, Router, extract::State, middleware, response::IntoResponse, routing::get};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::net::TcpListener;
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

fn build_app(
    state: MlState,
    config: &app_config::AppConfig,
    revocation_cache: Option<Arc<dyn CacheStore>>,
) -> Router {
    let (router, mut api) = OpenApiRouter::with_openapi(MlApiDoc::openapi())
        .routes(routes!(list_models))
        .routes(routes!(embed_text))
        .routes(routes!(compute_similarity))
        .split_for_parts();
    api.info.title = format!("{} — {}", config.project_name, state.service_name);

    let auth: Arc<dyn AuthProvider> = Arc::new(SingleOwnerAuth::from_config(config));
    let auth_mw_state = AuthMiddlewareState {
        auth,
        revocation_cache,
    };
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
    app_http::observe_router_with_timeout(
        app,
        config.service_name.clone(),
        std::time::Duration::from_secs(config.http_server_timeout_secs),
    )
}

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
    let config = hydrate_and_validate_config("ml-service").await?;
    let service_name = config.service_name.clone();
    let _log_guard = app_telemetry::init(&service_name, &config)?;
    let config = Arc::new(config);

    if config.ml_embedding_dim != 16 {
        tracing::warn!(
            ml_embedding_dim = config.ml_embedding_dim,
            "ML_EMBEDDING_DIM differs from built-in migration m0003 vector(16); ensure schema matches"
        );
    }

    let redis = RedisPool::connect(&config)?;
    let revocation_cache: Arc<dyn CacheStore> =
        Arc::new(PooledRedisCache::new(redis, service_name.clone()));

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

    let app = build_app(state, &config, Some(revocation_cache));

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
    let text = req.text;
    let registry = Arc::clone(&state.registry);
    let out = state
        .async_pool
        .run_bounded(async move {
            tokio::task::spawn_blocking(move || registry.run(&MlFlowRequest { model, text }))
                .await
                .map_err(|e| {
                    app_core::AppError::Internal(format!("ml inference task failed: {e}"))
                })?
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
        (status = 400, description = "Dimension mismatch or invalid vector", body = ErrorBody)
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use metrics_exporter_prometheus::PrometheusBuilder;
    use tower::ServiceExt as _;

    fn test_app() -> (Router, app_config::AppConfig) {
        let mut cfg = app_config::AppConfig::for_tests();
        cfg.service_name = "ml-service".to_string();
        let recorder = PrometheusBuilder::new().build_recorder();
        let handle = recorder.handle();
        let state = MlState {
            service_name: cfg.service_name.clone(),
            default_model: cfg.ml_model_default.clone(),
            registry: Arc::new(ModelRegistry::with_baseline(
                cfg.ml_model_default.clone(),
                cfg.ml_embedding_dim,
            )),
            async_pool: AsyncTaskPool::new(4),
            metrics: handle,
        };
        (
            build_app(
                state,
                &cfg,
                Some(Arc::new(app_cache::InMemoryCache::default())),
            ),
            cfg,
        )
    }

    async fn read_json(resp: axum::response::Response) -> serde_json::Value {
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .expect("body bytes");
        serde_json::from_slice(&bytes).expect("valid json")
    }

    #[tokio::test]
    async fn healthz_and_openapi_are_public_and_include_security_headers() {
        let (app, _) = test_app();
        let h_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(h_resp.status(), StatusCode::OK);
        assert_eq!(
            h_resp
                .headers()
                .get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        let o_resp = app
            .oneshot(
                Request::builder()
                    .uri("/openapi.json")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(o_resp.status(), StatusCode::OK);
        let doc = read_json(o_resp).await;
        for path in ["/api/v1/models", "/api/v1/embed", "/api/v1/similarity"] {
            assert!(
                doc["paths"].get(path).is_some(),
                "openapi missing path {path}"
            );
        }
    }

    #[tokio::test]
    async fn api_routes_reject_unauthenticated_requests() {
        let (app, _) = test_app();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/models")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn list_models_embed_and_similarity_round_trip() {
        let (app, cfg) = test_app();
        let api_key = cfg.owner_api_key.expose().to_string();

        let models_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/models")
                    .header("x-api-key", &api_key)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(models_resp.status(), StatusCode::OK);
        let models = read_json(models_resp).await;
        assert!(
            models["models"]
                .as_array()
                .is_some_and(|arr| !arr.is_empty())
        );

        let embed_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/embed")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"pure rust microservices"}"#))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(embed_resp.status(), StatusCode::OK);
        let emb = read_json(embed_resp).await;
        assert_eq!(emb["dimension"].as_u64(), Some(cfg.ml_embedding_dim as u64));
        let vec = emb["embedding"].clone();

        let sim_body = serde_json::json!({ "a": vec, "b": vec }).to_string();
        let sim_resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/similarity")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(sim_body))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(sim_resp.status(), StatusCode::OK);
        let sim = read_json(sim_resp).await;
        let score = sim["cosine_similarity"].as_f64().expect("score");
        assert!((score - 1.0).abs() < 1e-4, "expected ~1.0, got {score}");
    }

    #[tokio::test]
    async fn embed_and_similarity_validate_bad_inputs() {
        let (app, cfg) = test_app();
        let api_key = cfg.owner_api_key.expose().to_string();

        let bad_embed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/embed")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"   "}"#))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(bad_embed.status(), StatusCode::BAD_REQUEST);

        let bad_sim = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/similarity")
                    .header("x-api-key", &api_key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"a":[1.0,0.0],"b":[1.0]}"#))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(bad_sim.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn metrics_endpoint_renders_prometheus_text() {
        let (app, _) = test_app();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(ct.starts_with("text/plain"));
    }
}
