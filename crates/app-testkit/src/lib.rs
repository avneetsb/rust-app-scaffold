//! Shared test fixtures, fakes, and configuration helpers for unit and integration tests.

pub use app_cache::InMemoryCache;
pub use app_events::RecordingPublisher;
pub use app_notify::RecordingNotifier;
pub use app_resilience::{CircuitBreaker, RateLimiter};
pub use app_secrets::InMemorySecretProvider;
pub use app_storage::InMemoryBlobStore;

use app_config::AppConfig;
use app_core::AppResult;
use app_ml::ModelRegistry;

/// Build a validated default [`AppConfig`] suitable for isolated tests.
pub fn test_config() -> AppResult<AppConfig> {
    AppConfig::from_env()
}

/// Build a baseline [`ModelRegistry`] with deterministic embeddings for tests.
#[must_use]
pub fn test_ml_registry() -> ModelRegistry {
    ModelRegistry::with_baseline("baseline-embed-v1", 16)
}
