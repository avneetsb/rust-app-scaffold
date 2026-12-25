//! Dedicated OpenBao (Vault-API OSS, MPL-2.0) secret manager client with TTL caching.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_pools::HttpClientPool;
use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};

/// Maximum cached OpenBao secret paths retained in memory.
pub const MAX_CACHED_PATHS: usize = 256;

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
    refresh_lock: Arc<Mutex<()>>,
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
            refresh_lock: Arc::new(Mutex::new(())),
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

        // Single-flight guard prevents thundering-herd refreshes against OpenBao.
        let _flight = self.refresh_lock.lock().await;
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
        let now = Instant::now();
        let mut guard = self.cache.write().await;
        if guard.len() >= MAX_CACHED_PATHS && !guard.contains_key(path) {
            guard.retain(|_, v| v.expires_at > now);
            if guard.len() >= MAX_CACHED_PATHS
                && let Some(oldest) = guard
                    .iter()
                    .min_by_key(|(_, v)| v.expires_at)
                    .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(
            path.to_string(),
            CachedSecrets {
                values: values.clone(),
                expires_at: now + self.cache_ttl,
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

/// Hydrate optional runtime secrets from a [`SecretProvider`] into [`AppConfig`] when
/// `config.openbao_hydrate` is enabled. Missing paths/keys fall back gracefully with warnings.
pub async fn hydrate_config_secrets(
    config: &mut AppConfig,
    provider: &dyn SecretProvider,
) -> AppResult<usize> {
    if !config.openbao_hydrate {
        return Ok(0);
    }
    let mut updated = 0_usize;
    if let Ok(hash) = provider.get_secret("auth", "owner_password_hash").await
        && !hash.is_empty()
    {
        config.owner_password_hash = Some(hash);
        updated += 1;
    }
    if let Ok(key) = provider.get_secret("auth", "owner_api_key").await
        && !key.is_empty()
    {
        config.owner_api_key = key;
        updated += 1;
    }
    if let Ok(sig) = provider.get_secret("auth", "signing_key").await
        && !sig.is_empty()
    {
        config.auth_signing_key = sig;
        updated += 1;
    }
    tracing::info!(hydrated = updated, "runtime secret hydration completed");
    Ok(updated)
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

    #[tokio::test]
    async fn hydrate_config_secrets_applies_present_keys() {
        let provider = InMemorySecretProvider::default();
        provider.insert("auth", "owner_api_key", "vault-key").await;
        provider.insert("auth", "signing_key", "vault-sign").await;
        let mut cfg = AppConfig::from_env().expect("default config");
        cfg.openbao_hydrate = true;
        let count = hydrate_config_secrets(&mut cfg, &provider)
            .await
            .expect("hydrate ok");
        assert_eq!(count, 2);
        assert_eq!(cfg.owner_api_key.expose(), "vault-key");
        assert_eq!(cfg.auth_signing_key.expose(), "vault-sign");
    }
}
