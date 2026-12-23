//! Dedicated OpenBao (Vault-API OSS, MPL-2.0) secret manager client with TTL caching.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_pools::HttpClientPool;
use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Abstraction over secret retrieval so services stay testable without a live OpenBao server.
#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// Fetch a named key from a logical secret path.
    async fn get_secret(&self, path: &str, key: &str) -> AppResult<SecretString>;
}

#[derive(Debug, Deserialize)]
struct KvV2Envelope {
    data: KvV2Data,
}

#[derive(Debug, Deserialize)]
struct KvV2Data {
    data: HashMap<String, String>,
}

struct CachedSecrets {
    values: HashMap<String, String>,
    expires_at: Instant,
}

/// OpenBao HTTP KVv2 secret provider using the shared [`HttpClientPool`].
#[derive(Clone)]
pub struct OpenBaoClient {
    http: HttpClientPool,
    addr: String,
    token: SecretString,
    mount: String,
    prefix: String,
    cache_ttl: Duration,
    cache: Arc<RwLock<HashMap<String, CachedSecrets>>>,
}

impl OpenBaoClient {
    /// Create a new OpenBao client bound to the enforced [`HttpClientPool`].
    #[must_use]
    pub fn new(config: &AppConfig, http: HttpClientPool) -> Self {
        Self {
            http,
            addr: config.openbao_addr.trim_end_matches('/').to_string(),
            token: config.openbao_token.clone(),
            mount: config.openbao_mount_path.trim_matches('/').to_string(),
            prefix: config.openbao_secret_prefix.trim_matches('/').to_string(),
            cache_ttl: Duration::from_secs(config.openbao_cache_ttl_secs),
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    fn secret_url(&self, path: &str) -> String {
        let rel = path.trim_matches('/');
        if self.prefix.is_empty() {
            format!("{}/v1/{}/data/{}", self.addr, self.mount, rel)
        } else {
            format!(
                "{}/v1/{}/data/{}/{}",
                self.addr, self.mount, self.prefix, rel
            )
        }
    }

    async fn fetch_map(&self, path: &str) -> AppResult<HashMap<String, String>> {
        {
            let guard = self.cache.read().await;
            if let Some(entry) = guard.get(path)
                && entry.expires_at > Instant::now()
            {
                return Ok(entry.values.clone());
            }
        }

        let url = self.secret_url(path);
        let resp = self
            .http
            .client()
            .get(&url)
            .header("X-Vault-Token", self.token.expose())
            .send()
            .await
            .map_err(|e| AppError::Secret(format!("openbao request failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Secret(format!(
                "openbao returned status {}",
                resp.status()
            )));
        }

        let envelope: KvV2Envelope = resp
            .json()
            .await
            .map_err(|e| AppError::Secret(format!("invalid openbao payload: {e}")))?;

        let values = envelope.data.data;
        let mut guard = self.cache.write().await;
        guard.insert(
            path.to_string(),
            CachedSecrets {
                values: values.clone(),
                expires_at: Instant::now() + self.cache_ttl,
            },
        );
        tracing::debug!(secret_path = path, "refreshed secret cache from openbao");
        Ok(values)
    }

    /// Check OpenBao `/v1/sys/health` readiness endpoint.
    pub async fn health(&self) -> AppResult<()> {
        let url = format!("{}/v1/sys/health", self.addr);
        let resp = self
            .http
            .client()
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Unavailable(format!("openbao health failed: {e}")))?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(AppError::Unavailable(format!(
                "openbao unhealthy: {}",
                resp.status()
            )))
        }
    }
}

#[async_trait]
impl SecretProvider for OpenBaoClient {
    async fn get_secret(&self, path: &str, key: &str) -> AppResult<SecretString> {
        let values = self.fetch_map(path).await?;
        let val = values.get(key).ok_or_else(|| {
            AppError::NotFound(format!("secret key '{key}' not found at '{path}'"))
        })?;
        Ok(SecretString::new(val.clone()))
    }
}

/// In-memory secret provider for unit and integration testing without network access.
#[derive(Default, Clone)]
pub struct InMemorySecretProvider {
    entries: Arc<RwLock<HashMap<(String, String), String>>>,
}

impl InMemorySecretProvider {
    /// Store a test secret value in memory.
    pub async fn insert(&self, path: &str, key: &str, value: &str) {
        self.entries
            .write()
            .await
            .insert((path.to_string(), key.to_string()), value.to_string());
    }
}

#[async_trait]
impl SecretProvider for InMemorySecretProvider {
    async fn get_secret(&self, path: &str, key: &str) -> AppResult<SecretString> {
        let guard = self.entries.read().await;
        guard
            .get(&(path.to_string(), key.to_string()))
            .map(|v| SecretString::new(v.clone()))
            .ok_or_else(|| AppError::NotFound(format!("missing test secret {path}:{key}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_provider_returns_redacted_secret() {
        let provider = InMemorySecretProvider::default();
        provider.insert("db", "password", "s3cr3t").await;
        let secret = provider
            .get_secret("db", "password")
            .await
            .expect("secret exists");
        assert_eq!(secret.expose(), "s3cr3t");
        assert_eq!(format!("{secret}"), "[REDACTED]");
    }
}
