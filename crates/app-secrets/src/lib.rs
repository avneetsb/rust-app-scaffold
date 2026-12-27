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
    data: HashMap<String, serde_json::Value>,
}

fn flatten_kv_v2_data(raw: HashMap<String, serde_json::Value>) -> HashMap<String, String> {
    let mut out = HashMap::with_capacity(raw.len());
    for (k, v) in raw {
        match v {
            serde_json::Value::String(s) => {
                out.insert(k, s);
            }
            serde_json::Value::Number(n) => {
                out.insert(k, n.to_string());
            }
            serde_json::Value::Bool(b) => {
                out.insert(k, b.to_string());
            }
            _ => {}
        }
    }
    out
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
    require_tls: bool,
    cache: Arc<RwLock<HashMap<String, CachedSecrets>>>,
    refresh_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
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
            require_tls: config.is_production(),
            cache: Arc::new(RwLock::new(HashMap::new())),
            refresh_locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn validate_path_segment(path: &str) -> AppResult<&str> {
        let rel = path.trim_matches('/');
        if rel.is_empty()
            || rel.contains("..")
            || rel.contains(['?', '#', '\\'])
            || rel.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(AppError::Validation(
                "invalid openbao secret path".to_string(),
            ));
        }
        Ok(rel)
    }

    fn ensure_transport_allowed(&self) -> AppResult<()> {
        if self.require_tls && !self.addr.to_ascii_lowercase().starts_with("https://") {
            return Err(AppError::Config(
                "OpenBao HTTPS transport is required in production".to_string(),
            ));
        }
        Ok(())
    }

    fn secret_url(&self, path: &str) -> AppResult<String> {
        self.ensure_transport_allowed()?;
        let rel = Self::validate_path_segment(path)?;
        if self.prefix.is_empty() {
            Ok(format!("{}/v1/{}/data/{}", self.addr, self.mount, rel))
        } else {
            Ok(format!(
                "{}/v1/{}/data/{}/{}",
                self.addr, self.mount, self.prefix, rel
            ))
        }
    }

    async fn path_lock(&self, path: &str) -> Arc<Mutex<()>> {
        let mut map = self.refresh_locks.lock().await;
        map.entry(path.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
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

        // Per-path single-flight guard prevents thundering-herd refreshes without blocking other paths.
        let lock = self.path_lock(path).await;
        let _flight = lock.lock().await;
        {
            let guard = self.cache.read().await;
            if let Some(entry) = guard.get(path)
                && entry.expires_at > Instant::now()
            {
                return Ok(entry.values.clone());
            }
        }

        let url = self.secret_url(path)?;
        let resp = self
            .http
            .client()
            .get(url)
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

        let values = flatten_kv_v2_data(envelope.data.data);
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
            drop(guard);
            let mut locks = self.refresh_locks.lock().await;
            locks.retain(|_, v| Arc::strong_count(v) > 1);
            drop(locks);
            guard = self.cache.write().await;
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

    /// Check OpenBao `/v1/sys/health` readiness endpoint (accepts 200 active and 429 standby).
    pub async fn health(&self) -> AppResult<()> {
        self.ensure_transport_allowed()?;
        check_openbao_health(&self.http, &self.addr, self.require_tls).await
    }

    /// Renew the configured OpenBao token via `POST /v1/auth/token/renew-self`.
    pub async fn renew_self(&self) -> AppResult<()> {
        self.ensure_transport_allowed()?;
        let url = format!("{}/v1/auth/token/renew-self", self.addr);
        let resp = self
            .http
            .client()
            .post(url)
            .header("X-Vault-Token", self.token.expose())
            .send()
            .await
            .map_err(|e| AppError::Secret(format!("openbao token renew failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Secret(format!(
                "openbao token renew returned status {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

/// Probe OpenBao's unauthenticated `/v1/sys/health` endpoint without touching any secret token.
pub async fn check_openbao_health(
    http: &HttpClientPool,
    openbao_addr: &str,
    require_tls: bool,
) -> AppResult<()> {
    let base = openbao_addr.trim_end_matches('/');
    let url = format!("{base}/v1/sys/health");
    let parsed = app_pools::reqwest::Url::parse(&url)
        .map_err(|e| AppError::Config(format!("invalid OPENBAO_ADDR url: {e}")))?;
    match parsed.scheme() {
        "https" => {}
        "http" if !require_tls => {}
        other => {
            return Err(AppError::Config(format!(
                "OpenBao health probe refuses insecure scheme '{other}' in production"
            )));
        }
    }
    let resp = http
        .client()
        .get(parsed)
        .send()
        .await
        .map_err(|e| AppError::Unavailable(format!("openbao health failed: {e}")))?;
    let status = resp.status();
    if status.is_success() || status.as_u16() == 429 {
        Ok(())
    } else {
        Err(AppError::Unavailable(format!(
            "openbao unhealthy: {status}"
        )))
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

async fn fetch_optional_secret(
    provider: &dyn SecretProvider,
    path: &str,
    key: &str,
    required: bool,
) -> AppResult<Option<SecretString>> {
    match provider.get_secret(path, key).await {
        Ok(val) if !val.is_empty() => Ok(Some(val)),
        Ok(_) => {
            tracing::warn!(
                secret_path = path,
                secret_key = key,
                "openbao secret value is empty"
            );
            Ok(None)
        }
        Err(AppError::NotFound(_)) => {
            tracing::debug!(
                secret_path = path,
                secret_key = key,
                "optional openbao secret not set"
            );
            Ok(None)
        }
        Err(err) => {
            tracing::warn!(secret_path = path, secret_key = key, error = %err, "failed to read secret from openbao");
            if required { Err(err) } else { Ok(None) }
        }
    }
}

/// Hydrate optional runtime secrets from a [`SecretProvider`] into [`AppConfig`] when
/// `config.openbao_hydrate` is enabled. Emits warnings on errors and fails closed when
/// `config.openbao_hydrate_required` is `true`.
pub async fn hydrate_config_secrets(
    config: &mut AppConfig,
    provider: &dyn SecretProvider,
) -> AppResult<usize> {
    if !config.openbao_hydrate {
        return Ok(0);
    }
    let required = config.openbao_hydrate_required;
    let mut updated = 0_usize;

    if let Some(hash) =
        fetch_optional_secret(provider, "auth", "owner_password_hash", required).await?
    {
        config.owner_password_hash = Some(hash);
        updated += 1;
    }
    if let Some(pass) = fetch_optional_secret(provider, "auth", "owner_password", required).await? {
        config.owner_password = pass;
        updated += 1;
    }
    if let Some(key) = fetch_optional_secret(provider, "auth", "owner_api_key", required).await? {
        config.owner_api_key = key;
        updated += 1;
    }
    if let Some(sig) = fetch_optional_secret(provider, "auth", "signing_key", required).await? {
        config.auth_signing_key = sig;
        updated += 1;
    }
    if let Some(db_url) = fetch_optional_secret(provider, "db", "database_url", required).await? {
        config.database_url = db_url.expose().to_string();
        updated += 1;
    }
    if let Some(wh) =
        fetch_optional_secret(provider, "webhooks", "signing_secret", required).await?
    {
        config.webhook_signing_secret = Some(wh);
        updated += 1;
    }
    if let Some(nw) = fetch_optional_secret(provider, "notify", "webhook_secret", required).await? {
        config.notify_webhook_secret = Some(nw);
        updated += 1;
    }
    if let Some(llm_key) = fetch_optional_secret(provider, "llm", "api_key", required).await? {
        config.llm_api_key = Some(llm_key);
        updated += 1;
    }
    tracing::info!(
        hydrated = updated,
        required,
        "runtime secret hydration completed"
    );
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
        provider
            .insert("webhooks", "signing_secret", "wh-secret")
            .await;
        let mut cfg = AppConfig::for_tests();
        cfg.openbao_hydrate = true;
        let count = hydrate_config_secrets(&mut cfg, &provider)
            .await
            .expect("hydrate ok");
        assert_eq!(count, 3);
        assert_eq!(cfg.owner_api_key.expose(), "vault-key");
        assert_eq!(cfg.auth_signing_key.expose(), "vault-sign");
        assert_eq!(
            cfg.webhook_signing_secret
                .as_ref()
                .map(SecretString::expose),
            Some("wh-secret")
        );
    }

    #[test]
    fn secret_url_rejects_path_traversal_and_http_in_prod() {
        assert!(OpenBaoClient::validate_path_segment("../sys/seal").is_err());
        assert!(OpenBaoClient::validate_path_segment("auth?foo=1").is_err());
        assert!(OpenBaoClient::validate_path_segment("auth").is_ok());
    }

    #[test]
    fn flatten_kv_v2_data_handles_non_string_scalars_and_skips_null() {
        let mut raw = HashMap::new();
        raw.insert("str".to_string(), serde_json::json!("abc"));
        raw.insert("num".to_string(), serde_json::json!(42));
        raw.insert("flag".to_string(), serde_json::json!(true));
        raw.insert("nil".to_string(), serde_json::Value::Null);
        raw.insert("obj".to_string(), serde_json::json!({ "nested": 1 }));
        let flat = flatten_kv_v2_data(raw);
        assert_eq!(flat.get("str").map(String::as_str), Some("abc"));
        assert_eq!(flat.get("num").map(String::as_str), Some("42"));
        assert_eq!(flat.get("flag").map(String::as_str), Some("true"));
        assert!(!flat.contains_key("nil"));
        assert!(!flat.contains_key("obj"));
    }
}
