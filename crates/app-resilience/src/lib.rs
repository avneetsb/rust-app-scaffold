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

    /// Create a limiter with an explicit cap on tracked keys (enforces non-zero window).
    #[must_use]
    pub fn with_max_entries(max_requests: u32, window: Duration, max_entries: usize) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window: window.max(Duration::from_millis(1)),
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
            if guard.len() >= self.max_entries {
                // Prefer evicting an unblocked bucket so attackers cannot reset active rate-limit blocks.
                let victim = guard
                    .iter()
                    .filter(|(_, (count, _))| *count < self.max_requests)
                    .min_by_key(|(_, (_, started))| *started)
                    .or_else(|| guard.iter().min_by_key(|(_, (_, started))| *started))
                    .map(|(k, _)| k.clone());
                if let Some(k) = victim {
                    guard.remove(&k);
                }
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
    half_open_probe_started_at: Option<Instant>,
}

/// RAII guard for a Half-Open probe call; clears the in-flight flag on drop if the caller
/// is cancelled or panics before calling `record_success`/`record_failure`.
pub struct CircuitProbeGuard {
    inner: Arc<Mutex<BreakerInner>>,
    disarmed: bool,
}

impl CircuitProbeGuard {
    /// Prevent Drop from clearing the probe flag (call after recording success/failure).
    pub fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for CircuitProbeGuard {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        if let Ok(mut guard) = self.inner.try_lock() {
            guard.half_open_probe_started_at = None;
        } else {
            let inner = Arc::clone(&self.inner);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    inner.lock().await.half_open_probe_started_at = None;
                });
            }
        }
    }
}

/// Simple thread-safe circuit breaker with single-probe Half-Open gating and timeout self-healing.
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
                half_open_probe_started_at: None,
            })),
        }
    }

    /// Create a fresh independent breaker sharing the same threshold and cooldown settings.
    #[must_use]
    pub fn clone_fresh(&self) -> Self {
        Self::new(self.threshold, self.cooldown)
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

    /// Verify whether a call is currently allowed (permits only one probe while Half-Open).
    /// Automatically expires abandoned probes after `cooldown` so cancelled futures never deadlock.
    pub async fn allow(&self) -> AppResult<()> {
        let mut guard = self.inner.lock().await;
        match guard.opened_at {
            None => Ok(()),
            Some(ts) if ts.elapsed() >= self.cooldown => {
                if guard
                    .half_open_probe_started_at
                    .is_some_and(|started| started.elapsed() < self.cooldown)
                {
                    Err(AppError::Unavailable(
                        "circuit breaker half-open probe in flight".to_string(),
                    ))
                } else {
                    guard.half_open_probe_started_at = Some(Instant::now());
                    Ok(())
                }
            }
            Some(_) => Err(AppError::Unavailable("circuit breaker open".to_string())),
        }
    }

    /// Verify whether a call is allowed and return an RAII [`CircuitProbeGuard`] that clears
    /// the Half-Open probe flag if the caller exits early without recording success or failure.
    pub async fn allow_guard(&self) -> AppResult<CircuitProbeGuard> {
        let mut guard = self.inner.lock().await;
        match guard.opened_at {
            None => Ok(CircuitProbeGuard {
                inner: Arc::clone(&self.inner),
                disarmed: true,
            }),
            Some(ts) if ts.elapsed() >= self.cooldown => {
                if guard
                    .half_open_probe_started_at
                    .is_some_and(|started| started.elapsed() < self.cooldown)
                {
                    Err(AppError::Unavailable(
                        "circuit breaker half-open probe in flight".to_string(),
                    ))
                } else {
                    guard.half_open_probe_started_at = Some(Instant::now());
                    Ok(CircuitProbeGuard {
                        inner: Arc::clone(&self.inner),
                        disarmed: false,
                    })
                }
            }
            Some(_) => Err(AppError::Unavailable("circuit breaker open".to_string())),
        }
    }

    /// Record a successful call, closing the breaker.
    pub async fn record_success(&self) {
        let mut guard = self.inner.lock().await;
        guard.failures = 0;
        guard.opened_at = None;
        guard.half_open_probe_started_at = None;
    }

    /// Record a failure, tripping the breaker once `threshold` is reached.
    pub async fn record_failure(&self) {
        let mut guard = self.inner.lock().await;
        guard.failures = guard.failures.saturating_add(1);
        guard.half_open_probe_started_at = None;
        if guard.failures >= self.threshold {
            guard.opened_at = Some(Instant::now());
        }
    }
}

/// Sentinel stored during Phase 1 of two-phase idempotency claims.
pub const IDEMPOTENCY_IN_PROGRESS: &str = "__in_progress__";

/// Outcome of claiming an `Idempotency-Key` before executing side effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdempotencyClaim {
    /// Caller owns the key and must call [`complete_idempotency`] after finishing.
    Claimed,
    /// Another request already holds the in-flight claim.
    InProgress,
    /// Request already completed; replay this stored JSON body.
    Completed(String),
}

/// Phase 1 of two-phase idempotency: atomically claim `key` before performing side effects.
pub async fn claim_idempotency(
    cache: &dyn CacheStore,
    key: &str,
    ttl_secs: u64,
) -> AppResult<IdempotencyClaim> {
    let namespaced = format!("idemp:{key}");
    if cache
        .set_nx(&namespaced, IDEMPOTENCY_IN_PROGRESS, ttl_secs)
        .await?
    {
        return Ok(IdempotencyClaim::Claimed);
    }
    match cache.get_raw(&namespaced).await? {
        Some(raw) if raw == IDEMPOTENCY_IN_PROGRESS => Ok(IdempotencyClaim::InProgress),
        Some(raw) => Ok(IdempotencyClaim::Completed(raw)),
        None => Ok(IdempotencyClaim::InProgress),
    }
}

/// Phase 2 of two-phase idempotency: store the final response JSON for future replays.
pub async fn complete_idempotency(
    cache: &dyn CacheStore,
    key: &str,
    response_json: &str,
    ttl_secs: u64,
) -> AppResult<()> {
    let namespaced = format!("idemp:{key}");
    cache.set_raw(&namespaced, response_json, ttl_secs).await
}

/// Atomically claim or replay an `Idempotency-Key` via `SET NX EX` on any [`CacheStore`].
pub async fn check_or_store_idempotency(
    cache: &dyn CacheStore,
    key: &str,
    response_json: &str,
    ttl_secs: u64,
) -> AppResult<Option<String>> {
    let namespaced = format!("idemp:{key}");
    if cache.set_nx(&namespaced, response_json, ttl_secs).await? {
        return Ok(None);
    }
    cache.get_raw(&namespaced).await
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
    async fn circuit_breaker_half_open_probe_recovers_on_guard_drop_and_timeout() {
        let cb = CircuitBreaker::new(1, Duration::from_millis(30));
        cb.record_failure().await;
        tokio::time::sleep(Duration::from_millis(35)).await;

        // Guard drop releases Half-Open immediately so cancelled probes never deadlock.
        {
            let _guard = cb.allow_guard().await.expect("first probe allowed");
            assert!(cb.allow().await.is_err());
        }
        assert!(cb.allow().await.is_ok());

        // Even without a guard, an abandoned probe expires after cooldown.
        assert!(cb.allow().await.is_err());
        tokio::time::sleep(Duration::from_millis(35)).await;
        assert!(cb.allow().await.is_ok());
    }

    #[tokio::test]
    async fn two_phase_idempotency_transitions_cleanly() {
        let cache = InMemoryCache::default();
        assert_eq!(
            claim_idempotency(&cache, "k2", 60).await.expect("claim"),
            IdempotencyClaim::Claimed
        );
        assert_eq!(
            claim_idempotency(&cache, "k2", 60)
                .await
                .expect("in-progress"),
            IdempotencyClaim::InProgress
        );
        complete_idempotency(&cache, "k2", r#"{"ok":true}"#, 60)
            .await
            .expect("complete");
        assert_eq!(
            claim_idempotency(&cache, "k2", 60).await.expect("replay"),
            IdempotencyClaim::Completed(r#"{"ok":true}"#.to_string())
        );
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
