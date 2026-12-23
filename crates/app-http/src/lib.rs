//! Shared Axum response envelopes, graceful error mapping, OpenAPI schemas, and health routes.

use app_core::AppError;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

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
        AppError::Upstream(_) => StatusCode::BAD_GATEWAY,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = status_for_error(&self.inner);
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
        (status, Json(body)).into_response()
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
