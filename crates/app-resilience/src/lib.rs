//! Lightweight resilience primitives: rate limiting, circuit breaker, and idempotency keys.

use app_cache::CacheStore;
use app_core::{AppError, AppResult};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Fixed-window in-process rate limiter protecting external APIs and mutation endpoints.
#[derive(Clone)]
pub struct RateLimiter {
    max_requests: u32,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

impl RateLimiter {
    /// Create a limiter permitting `max_requests` per `window` per key.
    #[must_use]
    pub fn new(max_requests: u32, window: Duration) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window,
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Check and consume 1 request token for `key`.
    pub async fn check(&self, key: &str) -> AppResult<()> {
        let now = Instant::now();
        let mut guard = self.buckets.lock().await;
        let entry = guard.entry(key.to_string()).or_insert((0, now));
        if now.duration_since(entry.1) >= self.window {
            *entry = (0, now);
        }
        if entry.0 >= self.max_requests {
            return Err(AppError::Unavailable(format!(
                "rate limit exceeded for '{key}'"
            )));
        }
        entry.0 += 1;
        Ok(())
    }
}

/// Circuit breaker states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerState {
    /// Normal operation.
    Closed,
    /// Tripped after consecutive failures; calls fast-fail until cooldown elapses.
    Open,
    /// Cooldown elapsed; allowing a probe call.
    HalfOpen,
}

struct BreakerInner {
    failures: u32,
    opened_at: Option<Instant>,
}

/// Simple thread-safe circuit breaker protecting flaky downstream dependencies.
#[derive(Clone)]
pub struct CircuitBreaker {
    threshold: u32,
    cooldown: Duration,
    inner: Arc<Mutex<BreakerInner>>,
}

impl CircuitBreaker {
    /// Create a breaker that trips after `threshold` consecutive failures for `cooldown`.
    #[must_use]
    pub fn new(threshold: u32, cooldown: Duration) -> Self {
        Self {
            threshold: threshold.max(1),
            cooldown,
            inner: Arc::new(Mutex::new(BreakerInner {
                failures: 0,
                opened_at: None,
            })),
        }
    }

    /// Current circuit state.
    pub async fn state(&self) -> BreakerState {
        let guard = self.inner.lock().await;
        match guard.opened_at {
            None => BreakerState::Closed,
            Some(ts) if ts.elapsed() >= self.cooldown => BreakerState::HalfOpen,
            Some(_) => BreakerState::Open,
        }
    }

    /// Verify whether a call is currently allowed.
    pub async fn allow(&self) -> AppResult<()> {
        if self.state().await == BreakerState::Open {
            return Err(AppError::Unavailable("circuit breaker open".to_string()));
        }
        Ok(())
    }

    /// Record a successful call, closing the breaker.
    pub async fn record_success(&self) {
        let mut guard = self.inner.lock().await;
        guard.failures = 0;
        guard.opened_at = None;
    }

    /// Record a failure, tripping the breaker once `threshold` is reached.
    pub async fn record_failure(&self) {
        let mut guard = self.inner.lock().await;
        guard.failures += 1;
        if guard.failures >= self.threshold {
            guard.opened_at = Some(Instant::now());
        }
    }
}

/// Deduplicates mutating requests by `Idempotency-Key` using any [`CacheStore`].
pub async fn check_or_store_idempotency(
    cache: &dyn CacheStore,
    key: &str,
    response_json: &str,
    ttl_secs: u64,
) -> AppResult<Option<String>> {
    let namespaced = format!("idemp:{key}");
    if let Some(existing) = cache.get_raw(&namespaced).await? {
        return Ok(Some(existing));
    }
    cache.set_raw(&namespaced, response_json, ttl_secs).await?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_cache::InMemoryCache;

    #[tokio::test]
    async fn rate_limiter_blocks_after_limit() {
        let rl = RateLimiter::new(2, Duration::from_secs(60));
        assert!(rl.check("user").await.is_ok());
        assert!(rl.check("user").await.is_ok());
        assert!(rl.check("user").await.is_err());
    }

    #[tokio::test]
    async fn circuit_breaker_opens_and_recovers() {
        let cb = CircuitBreaker::new(2, Duration::from_millis(20));
        cb.record_failure().await;
        assert_eq!(cb.state().await, BreakerState::Closed);
        cb.record_failure().await;
        assert_eq!(cb.state().await, BreakerState::Open);
        assert!(cb.allow().await.is_err());
        tokio::time::sleep(Duration::from_millis(25)).await;
        assert_eq!(cb.state().await, BreakerState::HalfOpen);
        cb.record_success().await;
        assert_eq!(cb.state().await, BreakerState::Closed);
    }

    #[tokio::test]
    async fn idempotency_returns_cached_replay() {
        let cache = InMemoryCache::default();
        assert_eq!(
            check_or_store_idempotency(&cache, "req-1", r#"{"id":1}"#, 60)
                .await
                .ok()
                .flatten(),
            None
        );
        assert_eq!(
            check_or_store_idempotency(&cache, "req-1", r#"{"id":2}"#, 60)
                .await
                .ok()
                .flatten(),
            Some(r#"{"id":1}"#.to_string())
        );
    }
}
