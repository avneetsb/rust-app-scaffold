//! Lightweight resilience primitives: rate limiting, circuit breaker, and idempotency keys.

use app_cache::CacheStore;
use app_core::{AppError, AppResult};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Default cap on tracked keys inside [`RateLimiter`] to prevent unbounded memory growth.
pub const DEFAULT_RATE_LIMITER_MAX_ENTRIES: usize = 10_000;

/// Fixed-window in-process rate limiter protecting external APIs and mutation endpoints.
#[derive(Clone)]
pub struct RateLimiter {
    max_requests: u32,
    window: Duration,
    max_entries: usize,
    buckets: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

impl RateLimiter {
    /// Create a limiter permitting `max_requests` per `window` per key.
    #[must_use]
    pub fn new(max_requests: u32, window: Duration) -> Self {
        Self::with_max_entries(max_requests, window, DEFAULT_RATE_LIMITER_MAX_ENTRIES)
    }

    /// Create a limiter with an explicit cap on tracked keys.
    #[must_use]
    pub fn with_max_entries(max_requests: u32, window: Duration, max_entries: usize) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window,
            max_entries: max_entries.max(1),
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Check and consume 1 request token for `key`.
    pub async fn check(&self, key: &str) -> AppResult<()> {
        let _ = self.check_with_remaining(key).await?;
        Ok(())
    }

    /// Check and consume 1 token for `key`, returning remaining quota in the current window.
    pub async fn check_with_remaining(&self, key: &str) -> AppResult<u32> {
        let now = Instant::now();
        let mut guard = self.buckets.lock().await;
        if guard.len() >= self.max_entries && !guard.contains_key(key) {
            guard.retain(|_, (_, started)| now.duration_since(*started) < self.window);
            if guard.len() >= self.max_entries
                && let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, (_, started))| *started)
                    .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        let entry = guard.entry(key.to_string()).or_insert((0, now));
        let elapsed = now.duration_since(entry.1);
        if elapsed >= self.window {
            *entry = (0, now);
        }
        if entry.0 >= self.max_requests {
            let remaining = self.window.saturating_sub(now.duration_since(entry.1));
            let retry_after_secs = remaining.as_secs().max(1);
            return Err(AppError::RateLimited {
                message: format!("rate limit exceeded for '{key}'"),
                retry_after_secs,
            });
        }
        entry.0 += 1;
        Ok(self.max_requests.saturating_sub(entry.0))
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
        assert_eq!(rl.check_with_remaining("user").await.ok(), Some(1));
        assert_eq!(rl.check_with_remaining("user").await.ok(), Some(0));
        let err = rl.check("user").await.expect_err("third request blocked");
        assert!(matches!(err, AppError::RateLimited { .. }));
    }

    #[tokio::test]
    async fn rate_limiter_evicts_when_max_entries_reached() {
        let rl = RateLimiter::with_max_entries(2, Duration::from_secs(60), 3);
        for i in 0..10 {
            assert!(rl.check(&format!("k-{i}")).await.is_ok());
        }
        assert!(rl.buckets.lock().await.len() <= 3);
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
