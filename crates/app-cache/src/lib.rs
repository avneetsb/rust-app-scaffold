//! Pooled Redis/Valkey cache abstraction with key namespacing and JSON serialization.

use app_core::{AppError, AppResult};
use app_pools::RedisPool;
use async_trait::async_trait;
use deadpool_redis::redis::AsyncCommands;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Generic string-key cache interface decoupling services from Redis/Valkey specifics.
#[async_trait]
pub trait CacheStore: Send + Sync {
    /// Fetch a raw JSON string value by key.
    async fn get_raw(&self, key: &str) -> AppResult<Option<String>>;
    /// Set a raw JSON string value with TTL in seconds.
    async fn set_raw(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()>;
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

/// Serialize and store a typed value under `key` with TTL in seconds.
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
        conn.get(self.key(key))
            .await
            .map_err(|e| AppError::Cache(format!("redis GET failed: {e}")))
    }

    async fn set_raw(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()> {
        let mut conn = self.pool.get().await?;
        let _: () = conn
            .set_ex(self.key(key), value, ttl_secs)
            .await
            .map_err(|e| AppError::Cache(format!("redis SETEX failed: {e}")))?;
        Ok(())
    }

    async fn del(&self, key: &str) -> AppResult<()> {
        let mut conn = self.pool.get().await?;
        let _: () = conn
            .del(self.key(key))
            .await
            .map_err(|e| AppError::Cache(format!("redis DEL failed: {e}")))?;
        Ok(())
    }

    async fn ping(&self) -> AppResult<()> {
        let mut conn = self.pool.get().await?;
        let pong: String = deadpool_redis::redis::cmd("PING")
            .query_async(&mut conn)
            .await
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

/// Thread-safe in-memory cache implementation for fast unit tests.
#[derive(Default, Clone)]
pub struct InMemoryCache {
    data: Arc<RwLock<HashMap<String, String>>>,
}

#[async_trait]
impl CacheStore for InMemoryCache {
    async fn get_raw(&self, key: &str) -> AppResult<Option<String>> {
        Ok(self.data.read().await.get(key).cloned())
    }

    async fn set_raw(&self, key: &str, value: &str, _ttl_secs: u64) -> AppResult<()> {
        self.data
            .write()
            .await
            .insert(key.to_string(), value.to_string());
        Ok(())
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
}
