//! Shared Axum response envelopes, graceful error mapping, OpenAPI schemas, and health routes.

use app_config::AppConfig;
use app_core::{AppError, AppResult};
use app_pools::HttpClientPool;
use app_secrets::{OpenBaoClient, hydrate_config_secrets};
use app_telemetry::LogPoolGuard;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, MatchedPath, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use metrics_exporter_prometheus::PrometheusHandle;
use opentelemetry::propagation::Extractor;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower_http::timeout::TimeoutLayer;
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use utoipa::ToSchema;
use uuid::Uuid;

/// Validated correlation ID inserted into request extensions by [`observe_router`].
#[derive(Debug, Clone)]
pub struct RequestCorrelationId(pub String);

impl RequestCorrelationId {
    /// Parse as a UUID when possible (used for `ErrorBody.correlation_id` and `RequestContext`).
    #[must_use]
    pub fn as_uuid(&self) -> Option<Uuid> {
        Uuid::parse_str(&self.0).ok()
    }
}

struct HeaderExtractor<'a>(&'a HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|v| v.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(|k| k.as_str()).collect()
    }
}

struct InFlightGuard {
    service: String,
}

impl InFlightGuard {
    fn new(service: String) -> Self {
        metrics::gauge!("http_requests_in_flight", "service" => service.clone()).increment(1.0);
        Self { service }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        metrics::gauge!("http_requests_in_flight", "service" => self.service.clone())
            .decrement(1.0);
    }
}

fn sanitize_correlation_id(headers: &HeaderMap) -> String {
    if let Some(raw) = headers.get("x-request-id").and_then(|v| v.to_str().ok()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty()
            && trimmed.len() <= 128
            && trimmed.bytes().all(|b| b.is_ascii_graphic())
        {
            return trimmed.to_string();
        }
    }
    Uuid::now_v7().to_string()
}

/// Load raw [`AppConfig`], optionally hydrate secrets from OpenBao KVv2 *before* validation,
/// and enforce all configuration invariants. Call [`app_telemetry::init`] right afterward.
pub async fn hydrate_and_validate_config(default_service_name: &str) -> AppResult<AppConfig> {
    let mut config = AppConfig::from_env_raw()?;
    if config.service_name == "app" && !default_service_name.is_empty() {
        config.service_name = default_service_name.to_string();
    }
    if config.openbao_hydrate {
        let http = HttpClientPool::build(&config)?;
        let openbao = OpenBaoClient::new(&config, http);
        let _ = hydrate_config_secrets(&mut config, &openbao).await?;
    }
    config.validate()?;
    Ok(config)
}

/// Safe canonical service startup sequence enforcing exact order:
/// 1. Load raw [`AppConfig`] (without premature prod validation)
/// 2. Resolve effective `service_name`
/// 3. Optionally hydrate secrets from OpenBao KVv2 (before validation!)
/// 4. Validate ALL config invariants & production secret strength
/// 5. Initialize structured async logging, Prometheus histogram buckets, and W3C OTel tracing
pub async fn bootstrap_service_config(
    default_service_name: &str,
) -> AppResult<(AppConfig, LogPoolGuard)> {
    let config = hydrate_and_validate_config(default_service_name).await?;
    let service_name = config.service_name.clone();
    let telemetry = app_telemetry::init(&service_name, &config)?;
    Ok((config, telemetry))
}

/// Standard API error payload returned across all HTTP microservices.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Stable machine-readable error code.
    pub code: String,
    /// Redacted human-readable message.
    pub message: String,
    /// Optional correlation ID for tracing logs.
    pub correlation_id: Option<Uuid>,
}

/// Wrapper mapping [`AppError`] to an HTTP status and redacted JSON payload.
pub struct ApiError {
    /// Underlying application error.
    pub inner: AppError,
    /// Optional correlation ID.
    pub correlation_id: Option<Uuid>,
}

impl ApiError {
    /// Wrap an [`AppError`] without a correlation ID.
    #[must_use]
    pub fn new(inner: AppError) -> Self {
        Self {
            inner,
            correlation_id: None,
        }
    }

    /// Wrap an [`AppError`] with a correlation ID.
    #[must_use]
    pub fn with_correlation(inner: AppError, correlation_id: Uuid) -> Self {
        Self {
            inner,
            correlation_id: Some(correlation_id),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(inner: AppError) -> Self {
        Self::new(inner)
    }
}

/// Map an [`AppError`] to its canonical HTTP status code.
#[must_use]
pub const fn status_for_error(err: &AppError) -> StatusCode {
    match err {
        AppError::Validation(_) => StatusCode::BAD_REQUEST,
        AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
        AppError::Forbidden(_) => StatusCode::FORBIDDEN,
        AppError::NotFound(_) => StatusCode::NOT_FOUND,
        AppError::Conflict(_) => StatusCode::CONFLICT,
        AppError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
        AppError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
        AppError::Upstream(_) => StatusCode::BAD_GATEWAY,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = status_for_error(&self.inner);
        let retry_after = match &self.inner {
            AppError::RateLimited {
                retry_after_secs, ..
            } => Some(*retry_after_secs),
            _ => None,
        };
        if status.is_server_error() {
            tracing::error!(
                error = %self.inner,
                code = self.inner.code(),
                correlation_id = ?self.correlation_id,
                "http handler returned server error"
            );
        } else {
            tracing::warn!(
                error = %self.inner,
                code = self.inner.code(),
                correlation_id = ?self.correlation_id,
                "http handler returned client error"
            );
        }
        let body = ErrorBody {
            code: self.inner.code().to_string(),
            message: self.inner.public_message(),
            correlation_id: self.correlation_id,
        };
        let mut resp = (status, Json(body)).into_response();
        if let Some(secs) = retry_after
            && let Ok(val) = HeaderValue::from_str(&secs.max(1).to_string())
        {
            resp.headers_mut().insert("retry-after", val);
        }
        resp
    }
}

/// Health endpoint payload.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HealthStatus {
    /// Service name.
    pub service: String,
    /// Liveness/readiness status (`ok` or `degraded`).
    pub status: String,
    /// Individual dependency readiness details.
    pub checks: Vec<DependencyStatus>,
}

/// Per-dependency readiness result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DependencyStatus {
    /// Dependency name (e.g. `db`, `redis`, `nats`, `openbao`).
    pub name: String,
    /// True when dependency passed readiness check.
    pub ok: bool,
    /// Optional redacted error summary.
    pub detail: Option<String>,
}

/// Render Prometheus metrics text from a shared [`PrometheusHandle`].
pub fn render_metrics(handle: &PrometheusHandle) -> impl IntoResponse + use<> {
    (
        StatusCode::OK,
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        handle.render(),
    )
}

/// Maximum default HTTP request body size enforced by [`observe_router`] (2 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum default HTTP server request timeout enforced by [`observe_router`] (30s).
pub const DEFAULT_SERVER_TIMEOUT_SECS: u64 = 30;

/// Wait for `SIGINT` (Ctrl-C) or `SIGTERM` (Docker/Kubernetes stop) for graceful shutdown.
pub async fn shutdown_signal(service: String) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                let _ = sig.recv().await;
            }
            Err(err) => {
                tracing::warn!(error = %err, service = %service, "failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => tracing::info!(service = %service, "SIGINT received; starting graceful shutdown"),
        () = terminate => tracing::info!(service = %service, "SIGTERM received; starting graceful shutdown"),
    }
}

/// Attach automatic API observability (Prometheus request counters, true latency histogram
/// buckets, RAII in-flight gauge, W3C `traceparent` context extraction, bounded correlation ID
/// echo, security headers, body limit, and request timeout) to any Axum [`Router`].
///
/// Uses `.route_layer(...)` so Axum populates [`MatchedPath`] (preventing `route="unmatched"`).
pub fn observe_router<S>(router: Router<S>, service_name: impl Into<String>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    observe_router_with_timeout(
        router,
        service_name,
        Duration::from_secs(DEFAULT_SERVER_TIMEOUT_SECS),
    )
}

/// Same as [`observe_router`] with an explicit per-request timeout.
pub fn observe_router_with_timeout<S>(
    router: Router<S>,
    service_name: impl Into<String>,
    timeout: Duration,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let svc = Arc::new(service_name.into());
    router
        .route_layer(middleware::from_fn_with_state(svc, observe_middleware))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            timeout.max(Duration::from_secs(1)),
        ))
        .layer(DefaultBodyLimit::max(DEFAULT_MAX_BODY_BYTES))
}

async fn observe_middleware(
    State(service): State<Arc<String>>,
    mut req: Request,
    next: Next,
) -> Response {
    let method = req.method().as_str().to_string();
    let is_api_path = req.uri().path().starts_with("/api/");
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_string(), |p| p.as_str().to_string());
    let correlation_id = sanitize_correlation_id(req.headers());
    let traceparent = req
        .headers()
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);
    let parent_cx = opentelemetry::global::get_text_map_propagator(|prop| {
        prop.extract(&HeaderExtractor(req.headers()))
    });
    req.extensions_mut()
        .insert(RequestCorrelationId(correlation_id.clone()));

    let svc = service.as_str().to_string();
    let _in_flight = InFlightGuard::new(svc.clone());
    let start = Instant::now();

    let span = tracing::info_span!(
        "http.request",
        service = %svc,
        http.method = %method,
        http.route = %route,
        correlation_id = %correlation_id,
        traceparent = ?traceparent,
    );
    let _ = span.set_parent(parent_cx);

    let mut resp = next.run(req).instrument(span).await;
    let status = resp.status().as_u16().to_string();
    let elapsed_secs = start.elapsed().as_secs_f64();

    metrics::counter!(
        "http_requests_total",
        "service" => svc.clone(),
        "method" => method.clone(),
        "route" => route.clone(),
        "status" => status,
    )
    .increment(1);
    metrics::histogram!(
        "http_request_duration_seconds",
        "service" => svc,
        "method" => method,
        "route" => route,
    )
    .record(elapsed_secs);

    if let Ok(header_val) = HeaderValue::from_str(&correlation_id) {
        resp.headers_mut().insert("x-request-id", header_val);
    }
    resp.headers_mut().insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    resp.headers_mut()
        .insert("x-frame-options", HeaderValue::from_static("DENY"));
    resp.headers_mut()
        .insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    if is_api_path {
        resp.headers_mut()
            .insert("cache-control", HeaderValue::from_static("no-store"));
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, routing::get};
    use tower::ServiceExt;

    #[test]
    fn status_codes_match_error_variants() {
        assert_eq!(
            status_for_error(&AppError::Validation("bad".into())),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            status_for_error(&AppError::NotFound("x".into())),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status_for_error(&AppError::Unavailable("busy".into())),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            status_for_error(&AppError::Database("secret".into())),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn rate_limited_returns_429_with_retry_after_header() {
        let resp = ApiError::new(AppError::RateLimited {
            message: "login burst".into(),
            retry_after_secs: 42,
        })
        .into_response();
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            resp.headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()),
            Some("42")
        );
    }

    #[tokio::test]
    async fn observe_router_sets_security_headers_and_sanitizes_request_id() {
        let app = observe_router(
            Router::new().route("/items/{id}", get(|| async { "ok" })),
            "test-svc",
        );
        let req = Request::builder()
            .uri("/items/123")
            .header("x-request-id", "bad id with spaces")
            .body(Body::empty())
            .expect("req ok");
        let resp = app.oneshot(req).await.expect("resp ok");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            resp.headers()
                .get("x-frame-options")
                .and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        let rid = resp
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .expect("request id set");
        assert!(Uuid::parse_str(rid).is_ok());
    }
}
