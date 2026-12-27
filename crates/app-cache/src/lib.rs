//! Pooled Redis/Valkey cache abstraction with key namespacing, stampede-safe TTL jitter,
//! payload bounds, observability counters, and JSON serialization.

use app_core::{AppError, AppResult};
use app_pools::RedisPool;
use async_trait::async_trait;
use deadpool_redis::redis::AsyncCommands;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

/// Maximum serialized payload size accepted by [`CacheStore`] writes (1 MiB).
pub const MAX_CACHE_VALUE_BYTES: usize = 1024 * 1024;
/// Default timeout applied to individual Redis/Valkey commands.
pub const DEFAULT_REDIS_CMD_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum entries kept in [`InMemoryCache`] to mirror bounded production cache usage.
pub const DEFAULT_IN_MEMORY_MAX_ENTRIES: usize = 10_000;

/// Reject unbounded TTL (`0`) and oversized payloads before hitting Redis/Valkey.
pub fn validate_cache_write(value: &str, ttl_secs: u64) -> AppResult<()> {
    if ttl_secs == 0 {
        return Err(AppError::Validation(
            "cache ttl_secs must be > 0 (unbounded keys are forbidden)".to_string(),
        ));
    }
    if value.len() > MAX_CACHE_VALUE_BYTES {
        return Err(AppError::Validation(format!(
            "cache value exceeds {MAX_CACHE_VALUE_BYTES} bytes (got {})",
            value.len()
        )));
    }
    Ok(())
}

/// Apply ±10% jitter to a cache TTL to avoid synchronized expiry stampedes (always >= 1s).
#[must_use]
pub fn jittered_ttl(base_secs: u64) -> u64 {
    let base = base_secs.max(1);
    let spread = base / 10;
    if spread == 0 {
        return base;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u64, |d| u64::from(d.subsec_nanos()));
    let range = spread.saturating_mul(2).saturating_add(1);
    let offset = nanos % range;
    base.saturating_sub(spread).saturating_add(offset).max(1)
}

/// Generic string-key cache interface decoupling services from Redis/Valkey specifics.
#[async_trait]
pub trait CacheStore: Send + Sync {
    /// Fetch a raw JSON string value by key.
    async fn get_raw(&self, key: &str) -> AppResult<Option<String>>;
    /// Set a raw JSON string value with positive TTL in seconds.
    async fn set_raw(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()>;
    /// Atomically set `key` only if it does not already exist (`SET NX EX`), returning `true` if set.
    async fn set_nx(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<bool>;
    /// Delete a key from cache.
    async fn del(&self, key: &str) -> AppResult<()>;
    /// Readiness probe.
    async fn ping(&self) -> AppResult<()>;
}

/// Typed helper extensions over any [`CacheStore`].
pub async fn get_json<T: DeserializeOwned>(
    cache: &dyn CacheStore,
    key: &str,
) -> AppResult<Option<T>> {
    match cache.get_raw(key).await? {
        Some(raw) => serde_json::from_str(&raw)
            .map(Some)
            .map_err(|e| AppError::Cache(format!("cache deserialize failed for '{key}': {e}"))),
        None => Ok(None),
    }
}

/// Serialize and store a typed value under `key` with positive TTL in seconds.
pub async fn set_json<T: Serialize + Sync>(
    cache: &dyn CacheStore,
    key: &str,
    value: &T,
    ttl_secs: u64,
) -> AppResult<()> {
    let raw = serde_json::to_string(value)
        .map_err(|e| AppError::Cache(format!("cache serialize failed for '{key}': {e}")))?;
    cache.set_raw(key, &raw, ttl_secs).await
}

/// Maximum per-key locks tracked by [`SingleFlightGroup`].
pub const MAX_SINGLE_FLIGHT_LOCKS: usize = 1024;

/// Bounded per-key lock table coalescing concurrent cache misses onto one source load.
#[derive(Clone, Default)]
pub struct SingleFlightGroup {
    locks: Arc<tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

impl SingleFlightGroup {
    /// Acquire (or create) the per-key lock while pruning idle entries when near capacity.
    pub async fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.locks.lock().await;
        if map.len() >= MAX_SINGLE_FLIGHT_LOCKS && !map.contains_key(key) {
            map.retain(|_, v| Arc::strong_count(v) > 1);
            if map.len() >= MAX_SINGLE_FLIGHT_LOCKS
                && let Some(victim) = map.keys().next().cloned()
            {
                map.remove(&victim);
            }
        }
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

/// Cache-aside helper with single-flight coalescing across concurrent misses.
pub async fn single_flight_get_or_load_json<T, F, Fut>(
    cache: &dyn CacheStore,
    group: &SingleFlightGroup,
    key: &str,
    base_ttl_secs: u64,
    loader: F,
) -> AppResult<T>
where
    T: Serialize + DeserializeOwned + Sync,
    F: FnOnce() -> Fut,
    Fut: Future<Output = AppResult<T>>,
{
    if let Ok(Some(hit)) = get_json::<T>(cache, key).await {
        return Ok(hit);
    }
    let key_lock = group.lock_for(key).await;
    let _flight = key_lock.lock().await;
    get_or_load_json(cache, key, base_ttl_secs, loader).await
}

/// Cache-aside helper with metrics, graceful read/write degradation, and stampede-safe jittered TTL.
pub async fn get_or_load_json<T, F, Fut>(
    cache: &dyn CacheStore,
    key: &str,
    base_ttl_secs: u64,
    loader: F,
) -> AppResult<T>
where
    T: Serialize + DeserializeOwned + Sync,
    F: FnOnce() -> Fut,
    Fut: Future<Output = AppResult<T>>,
{
    match get_json::<T>(cache, key).await {
        Ok(Some(hit)) => {
            return Ok(hit);
        }
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(error = %err, key, "cache read failed; falling back to source loader");
        }
    }

    let value = loader().await?;
    let ttl = jittered_ttl(base_ttl_secs);
    if let Err(err) = set_json(cache, key, &value, ttl).await {
        tracing::warn!(error = %err, key, ttl, "cache populate failed; returning source value");
    }
    Ok(value)
}

/// Production Redis/Valkey cache backed by the enforced [`RedisPool`].
#[derive(Clone)]
pub struct PooledRedisCache {
    pool: RedisPool,
    namespace: String,
}

impl PooledRedisCache {
    /// Create a namespaced cache backed by [`RedisPool`].
    #[must_use]
    pub fn new(pool: RedisPool, namespace: impl Into<String>) -> Self {
        Self {
            pool,
            namespace: namespace.into(),
        }
    }

    fn key(&self, key: &str) -> String {
        format!("{}:{}", self.namespace, key)
    }
}

#[async_trait]
impl CacheStore for PooledRedisCache {
    async fn get_raw(&self, key: &str) -> AppResult<Option<String>> {
        let mut conn = self.pool.get().await?;
        let res = tokio::time::timeout(
            DEFAULT_REDIS_CMD_TIMEOUT,
            conn.get::<_, Option<String>>(self.key(key)),
        )
        .await
        .map_err(|_| AppError::Cache("redis GET timed out".to_string()))?;
        match res {
            Ok(Some(v)) => {
                metrics::counter!("cache_ops_total", "op" => "get", "result" => "hit").increment(1);
                Ok(Some(v))
            }
            Ok(None) => {
                metrics::counter!("cache_ops_total", "op" => "get", "result" => "miss")
                    .increment(1);
                Ok(None)
            }
            Err(e) => {
                metrics::counter!("cache_ops_total", "op" => "get", "result" => "error")
                    .increment(1);
                Err(AppError::Cache(format!("redis GET failed: {e}")))
            }
        }
    }

    async fn set_raw(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()> {
        validate_cache_write(value, ttl_secs)?;
        let mut conn = self.pool.get().await?;
        let res = tokio::time::timeout(
            DEFAULT_REDIS_CMD_TIMEOUT,
            conn.set_ex::<_, _, ()>(self.key(key), value, ttl_secs),
        )
        .await
        .map_err(|_| AppError::Cache("redis SETEX timed out".to_string()))?;
        match res {
            Ok(()) => {
                metrics::counter!("cache_ops_total", "op" => "set", "result" => "ok").increment(1);
                Ok(())
            }
            Err(e) => {
                metrics::counter!("cache_ops_total", "op" => "set", "result" => "error")
                    .increment(1);
                Err(AppError::Cache(format!("redis SETEX failed: {e}")))
            }
        }
    }

    async fn set_nx(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<bool> {
        validate_cache_write(value, ttl_secs)?;
        let mut conn = self.pool.get().await?;
        let res: Result<Option<String>, _> = tokio::time::timeout(
            DEFAULT_REDIS_CMD_TIMEOUT,
            deadpool_redis::redis::cmd("SET")
                .arg(self.key(key))
                .arg(value)
                .arg("NX")
                .arg("EX")
                .arg(ttl_secs)
                .query_async(&mut conn),
        )
        .await
        .map_err(|_| AppError::Cache("redis SET NX timed out".to_string()))?;
        match res {
            Ok(Some(ok)) => Ok(ok == "OK"),
            Ok(None) => Ok(false),
            Err(e) => Err(AppError::Cache(format!("redis SET NX failed: {e}"))),
        }
    }

    async fn del(&self, key: &str) -> AppResult<()> {
        let mut conn = self.pool.get().await?;
        let res = tokio::time::timeout(DEFAULT_REDIS_CMD_TIMEOUT, conn.del::<_, ()>(self.key(key)))
            .await
            .map_err(|_| AppError::Cache("redis DEL timed out".to_string()))?;
        match res {
            Ok(()) => {
                metrics::counter!("cache_ops_total", "op" => "del", "result" => "ok").increment(1);
                Ok(())
            }
            Err(e) => {
                metrics::counter!("cache_ops_total", "op" => "del", "result" => "error")
                    .increment(1);
                Err(AppError::Cache(format!("redis DEL failed: {e}")))
            }
        }
    }

    async fn ping(&self) -> AppResult<()> {
        let mut conn = self.pool.get().await?;
        let pong: String = tokio::time::timeout(
            DEFAULT_REDIS_CMD_TIMEOUT,
            deadpool_redis::redis::cmd("PING").query_async(&mut conn),
        )
        .await
        .map_err(|_| AppError::Unavailable("redis PING timed out".to_string()))?
        .map_err(|e| AppError::Unavailable(format!("redis PING failed: {e}")))?;
        if pong == "PONG" {
            Ok(())
        } else {
            Err(AppError::Unavailable(format!(
                "unexpected redis PING response: {pong}"
            )))
        }
    }
}

/// Thread-safe in-memory cache implementation enforcing TTL expiry for fast unit tests.
#[derive(Default, Clone)]
pub struct InMemoryCache {
    data: Arc<RwLock<HashMap<String, (String, Instant)>>>,
}

#[async_trait]
impl CacheStore for InMemoryCache {
    async fn get_raw(&self, key: &str) -> AppResult<Option<String>> {
        let now = Instant::now();
        {
            let guard = self.data.read().await;
            match guard.get(key) {
                Some((value, expires_at)) if *expires_at > now => return Ok(Some(value.clone())),
                None => return Ok(None),
                Some(_) => {}
            }
        }
        let mut guard = self.data.write().await;
        if let Some((_, expires_at)) = guard.get(key)
            && *expires_at <= now
        {
            guard.remove(key);
        }
        Ok(None)
    }

    async fn set_raw(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()> {
        validate_cache_write(value, ttl_secs)?;
        let now = Instant::now();
        let expires_at = now + Duration::from_secs(ttl_secs);
        let mut guard = self.data.write().await;
        if guard.len() >= DEFAULT_IN_MEMORY_MAX_ENTRIES && !guard.contains_key(key) {
            guard.retain(|_, (_, exp)| *exp > now);
            if guard.len() >= DEFAULT_IN_MEMORY_MAX_ENTRIES
                && let Some(oldest) = guard
                    .iter()
                    .min_by_key(|(_, (_, exp))| *exp)
                    .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(key.to_string(), (value.to_string(), expires_at));
        Ok(())
    }

    async fn set_nx(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<bool> {
        validate_cache_write(value, ttl_secs)?;
        let now = Instant::now();
        let expires_at = now + Duration::from_secs(ttl_secs);
        let mut guard = self.data.write().await;
        if let Some((_, existing_exp)) = guard.get(key)
            && *existing_exp > now
        {
            return Ok(false);
        }
        if guard.len() >= DEFAULT_IN_MEMORY_MAX_ENTRIES && !guard.contains_key(key) {
            guard.retain(|_, (_, exp)| *exp > now);
            if guard.len() >= DEFAULT_IN_MEMORY_MAX_ENTRIES
                && let Some(oldest) = guard
                    .iter()
                    .min_by_key(|(_, (_, exp))| *exp)
                    .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(key.to_string(), (value.to_string(), expires_at));
        Ok(true)
    }

    async fn del(&self, key: &str) -> AppResult<()> {
        self.data.write().await.remove(key);
        Ok(())
    }

    async fn ping(&self) -> AppResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Sample {
        id: u32,
        label: String,
    }

    #[tokio::test]
    async fn typed_json_round_trip() {
        let cache = InMemoryCache::default();
        let sample = Sample {
            id: 7,
            label: "ok".to_string(),
        };
        assert!(set_json(&cache, "item:7", &sample, 60).await.is_ok());
        assert_eq!(
            get_json::<Sample>(&cache, "item:7").await.ok().flatten(),
            Some(sample)
        );
        assert!(cache.del("item:7").await.is_ok());
        assert_eq!(
            get_json::<Sample>(&cache, "item:7").await.ok().flatten(),
            None
        );
    }

    #[tokio::test]
    async fn rejects_zero_ttl_and_oversized_payload() {
        let cache = InMemoryCache::default();
        assert!(cache.set_raw("k", "v", 0).await.is_err());
        let big = "x".repeat(MAX_CACHE_VALUE_BYTES + 1);
        assert!(cache.set_raw("big", &big, 60).await.is_err());
    }

    #[tokio::test]
    async fn in_memory_cache_expires_after_ttl() {
        let cache = InMemoryCache::default();
        assert!(cache.set_raw("ephemeral", "val", 1).await.is_ok());
        assert_eq!(
            cache.get_raw("ephemeral").await.ok().flatten().as_deref(),
            Some("val")
        );
        tokio::time::sleep(Duration::from_millis(1050)).await;
        assert_eq!(cache.get_raw("ephemeral").await.ok().flatten(), None);
    }

    #[test]
    fn jittered_ttl_stays_within_bounds() {
        for _ in 0..32 {
            let j = jittered_ttl(100);
            assert!((90..=110).contains(&j), "unexpected jittered ttl: {j}");
        }
        assert_eq!(jittered_ttl(0), 1);
        assert_eq!(jittered_ttl(5), 5);
    }

    #[tokio::test]
    async fn get_or_load_json_caches_and_recovers_on_miss() {
        let cache = InMemoryCache::default();
        let loads = Arc::new(AtomicUsize::new(0));

        let l1 = Arc::clone(&loads);
        let first: Sample = get_or_load_json(&cache, "sample:1", 60, || async move {
            l1.fetch_add(1, Ordering::SeqCst);
            Ok(Sample {
                id: 1,
                label: "loaded".to_string(),
            })
        })
        .await
        .expect("first load ok");

        let l2 = Arc::clone(&loads);
        let second: Sample = get_or_load_json(&cache, "sample:1", 60, || async move {
            l2.fetch_add(1, Ordering::SeqCst);
            Ok(Sample {
                id: 99,
                label: "should-not-run".to_string(),
            })
        })
        .await
        .expect("second load hits cache");

        assert_eq!(first, second);
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn in_memory_cache_and_get_or_load_json_handle_corrupt_json_gracefully() {
        let cache = InMemoryCache::default();
        assert!(cache.set_raw("corrupt:1", "{not-json", 60).await.is_ok());
        let recovered: Sample = get_or_load_json(&cache, "corrupt:1", 60, || async {
            Ok(Sample {
                id: 7,
                label: "recovered".to_string(),
            })
        })
        .await
        .expect("corrupt cache falls back to loader");
        assert_eq!(recovered.id, 7);
        assert_eq!(recovered.label, "recovered");
    }

    #[tokio::test]
    async fn set_nx_enforces_max_entries_and_single_flight_coalesces() {
        let cache = InMemoryCache::default();
        for i in 0..(DEFAULT_IN_MEMORY_MAX_ENTRIES + 5) {
            assert!(
                cache
                    .set_nx(&format!("k-{i}"), "1", 60)
                    .await
                    .expect("set_nx")
            );
        }
        assert!(cache.data.read().await.len() <= DEFAULT_IN_MEMORY_MAX_ENTRIES);

        let group = SingleFlightGroup::default();
        let cache_shared = Arc::new(InMemoryCache::default());
        let loads = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let c = Arc::clone(&cache_shared);
            let g = group.clone();
            let l = Arc::clone(&loads);
            handles.push(tokio::spawn(async move {
                single_flight_get_or_load_json(c.as_ref(), &g, "sf:1", 60, || async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    l.fetch_add(1, Ordering::SeqCst);
                    Ok(Sample {
                        id: 42,
                        label: "coalesced".to_string(),
                    })
                })
                .await
                .expect("load ok")
            }));
        }
        for h in handles {
            assert_eq!(h.await.expect("join").id, 42);
        }
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }
}
