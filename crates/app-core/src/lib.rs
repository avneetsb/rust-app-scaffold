//! Core domain primitives, graceful error hierarchy, pagination, and redaction helpers.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;
use zeroize::Zeroize;

/// Shared result alias across all workspace crates and services.
pub type AppResult<T> = Result<T, AppError>;

/// Unified, serializable application error enum supporting graceful error handling.
#[derive(Debug, Error)]
pub enum AppError {
    /// Invalid client input or validation rule failure.
    #[error("validation error: {0}")]
    Validation(String),

    /// Requested resource does not exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// Conflict such as duplicate key or illegal state transition.
    #[error("conflict: {0}")]
    Conflict(String),

    /// Authentication failure.
    #[error("unauthorized: {0}")]
    Unauthorized(String),

    /// Authorization failure.
    #[error("forbidden: {0}")]
    Forbidden(String),

    /// Dependency timeout or bounded pool exhaustion.
    #[error("service unavailable: {0}")]
    Unavailable(String),

    /// Request rejected by rate limiter.
    #[error("rate limited: {message}")]
    RateLimited {
        /// Internal reason / key context.
        message: String,
        /// Recommended wait duration before retrying (seconds).
        retry_after_secs: u64,
    },

    /// Secret manager failure.
    #[error("secret manager error: {0}")]
    Secret(String),

    /// Database layer failure.
    #[error("database error: {0}")]
    Database(String),

    /// Cache layer failure.
    #[error("cache error: {0}")]
    Cache(String),

    /// Event/queue layer failure.
    #[error("queue error: {0}")]
    Queue(String),

    /// Upstream HTTP egress failure.
    #[error("upstream http error: {0}")]
    Upstream(String),

    /// Machine learning pipeline failure.
    #[error("ml error: {0}")]
    Ml(String),

    /// Configuration loading or validation failure.
    #[error("configuration error: {0}")]
    Config(String),

    /// Catch-all internal failure (never leaks sensitive details externally).
    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    /// Stable machine-readable error code for API responses and logs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "VALIDATION_ERROR",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::Forbidden(_) => "FORBIDDEN",
            Self::Unavailable(_) => "SERVICE_UNAVAILABLE",
            Self::RateLimited { .. } => "RATE_LIMITED",
            Self::Secret(_) => "SECRET_ERROR",
            Self::Database(_) => "DATABASE_ERROR",
            Self::Cache(_) => "CACHE_ERROR",
            Self::Queue(_) => "QUEUE_ERROR",
            Self::Upstream(_) => "UPSTREAM_ERROR",
            Self::Ml(_) => "ML_ERROR",
            Self::Config(_) => "CONFIG_ERROR",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Indicates whether the failure is potentially transient and safe to retry.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Unavailable(_)
                | Self::RateLimited { .. }
                | Self::Upstream(_)
                | Self::Queue(_)
                | Self::Cache(_)
        )
    }

    /// Redacted message safe to expose to external API clients.
    #[must_use]
    pub fn public_message(&self) -> String {
        match self {
            Self::Validation(m) | Self::NotFound(m) | Self::Conflict(m) => m.clone(),
            Self::Unauthorized(_) => "authentication required".to_string(),
            Self::Forbidden(_) => "access denied".to_string(),
            Self::Unavailable(_) => "service temporarily unavailable".to_string(),
            Self::RateLimited { .. } => "too many requests; please retry later".to_string(),
            _ => "an unexpected internal error occurred".to_string(),
        }
    }
}

/// Wrapper that prevents accidental logging and zeroizes memory on drop.
#[derive(Clone, Deserialize)]
pub struct SecretString(String);

impl SecretString {
    /// Wrap a raw secret string.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Borrow the raw secret strictly at the point of use.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Returns true if the wrapped secret is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes().ct_eq(other.0.as_bytes()).into()
    }
}

impl Eq for SecretString {}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Correlation context propagated across HTTP requests, queues, and background tasks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestContext {
    /// Unique identifier for tracing a single request or job across services.
    pub correlation_id: Uuid,
    /// UTC timestamp when the context was created.
    pub timestamp: DateTime<Utc>,
    /// Logical caller or service name.
    pub source: String,
}

impl RequestContext {
    /// Create a new context with a time-ordered UUIDv7 correlation ID.
    #[must_use]
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            correlation_id: Uuid::now_v7(),
            timestamp: Utc::now(),
            source: source.into(),
        }
    }
}

/// Standard bounded pagination parameters.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PageRequest {
    /// 1-based page number.
    pub page: u64,
    /// Number of items per page (bounded to `1..=100`).
    pub per_page: u64,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            page: 1,
            per_page: 20,
        }
    }
}

impl PageRequest {
    /// Maximum allowed page size to protect database reads.
    pub const MAX_PER_PAGE: u64 = 100;
    /// Maximum allowed 1-based page number to prevent huge OFFSET scans and `i64` overflow.
    pub const MAX_PAGE: u64 = 10_000;

    /// Validate and normalize pagination bounds.
    pub fn validate(&self) -> AppResult<(u64, u64)> {
        if self.page == 0 || self.page > Self::MAX_PAGE {
            return Err(AppError::Validation(format!(
                "page must be between 1 and {}",
                Self::MAX_PAGE
            )));
        }
        if self.per_page == 0 || self.per_page > Self::MAX_PER_PAGE {
            return Err(AppError::Validation(format!(
                "per_page must be between 1 and {}",
                Self::MAX_PER_PAGE
            )));
        }
        let offset = (self.page - 1).saturating_mul(self.per_page);
        Ok((offset, self.per_page))
    }
}

/// Paginated API collection envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageResponse<T> {
    /// Returned items for the current page.
    pub items: Vec<T>,
    /// 1-based current page number.
    pub page: u64,
    /// Page size requested.
    pub per_page: u64,
    /// Total matching items across all pages.
    pub total: u64,
}

/// Shared lifecycle trait for services, pools, and background workers.
#[async_trait]
pub trait HealthCheck: Send + Sync {
    /// Component name surfaced in `/readyz`.
    fn name(&self) -> &str;

    /// Verify readiness of the component.
    async fn check(&self) -> AppResult<()>;
}

/// Validate that a user-supplied string is non-empty and within length bounds.
pub fn validate_non_empty(field: &str, value: &str, max_len: usize) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(format!("{field} cannot be empty")));
    }
    if trimmed.len() > max_len {
        return Err(AppError::Validation(format!(
            "{field} exceeds max length {max_len}"
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_is_redacted_in_debug_and_display() {
        let s = SecretString::new("super-secret-value");
        assert_eq!(format!("{s}"), "[REDACTED]");
        assert_eq!(format!("{s:?}"), "SecretString([REDACTED])");
        assert_eq!(s.expose(), "super-secret-value");
    }

    #[test]
    fn page_request_validates_bounds() {
        assert_eq!(
            PageRequest {
                page: 2,
                per_page: 25
            }
            .validate()
            .ok(),
            Some((25, 25))
        );
        assert!(
            PageRequest {
                page: 0,
                per_page: 10
            }
            .validate()
            .is_err()
        );
        assert!(
            PageRequest {
                page: 1,
                per_page: 101
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn public_message_redacts_internal_errors() {
        let err = AppError::Database("password=leaked".to_string());
        assert_eq!(
            err.public_message(),
            "an unexpected internal error occurred"
        );
        assert_eq!(err.code(), "DATABASE_ERROR");
        assert!(!err.is_retryable());
        assert!(AppError::Unavailable("pool busy".to_string()).is_retryable());
    }

    #[test]
    fn validate_non_empty_trims_and_rejects_blank() {
        assert_eq!(
            validate_non_empty("name", "  alpha  ", 16).ok(),
            Some("alpha".to_string())
        );
        assert!(validate_non_empty("name", "   ", 16).is_err());
        assert!(validate_non_empty("name", "toolong", 3).is_err());
    }
}
