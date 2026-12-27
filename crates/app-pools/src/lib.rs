//! Enforced connection and concurrency pooling hub for the entire workspace.
//!
//! Direct construction of raw database, Redis, HTTP, NATS, or unbounded async/write primitives
//! outside this crate is forbidden by `scripts/check-architecture.sh`.

use app_config::AppConfig;
use app_core::{AppError, AppResult};
use async_nats::jetstream;
use deadpool_redis::{Config as RedisConfig, Pool as DeadPoolRedis, Runtime};
use sea_orm::{ConnectOptions, Database, DatabaseConnection};
use std::collections::BTreeSet;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

pub use async_nats;
pub use deadpool_redis;
pub use reqwest;
pub use sea_orm;

/// Bounded PostgreSQL connection pool managed via SeaORM.
#[derive(Clone)]
pub struct DbPool {
    conn: DatabaseConnection,
    max_connections: u32,
}

impl DbPool {
    /// Connect and initialize a bounded PostgreSQL pool from [`AppConfig`] with startup retries.
    pub async fn connect(config: &AppConfig) -> AppResult<Self> {
        let mut opts = ConnectOptions::new(config.database_url.clone());
        opts.max_connections(config.db_pool_max_connections)
            .min_connections(config.db_pool_min_connections)
            .connect_timeout(Duration::from_secs(config.db_pool_connect_timeout_secs))
            .acquire_timeout(Duration::from_secs(config.db_pool_acquire_timeout_secs))
            .idle_timeout(Duration::from_secs(config.db_pool_idle_timeout_secs))
            .max_lifetime(Duration::from_secs(config.db_pool_max_lifetime_secs))
            .sqlx_logging(false);

        let mut last_err = String::new();
        for attempt in 1..=3_u64 {
            match Database::connect(opts.clone()).await {
                Ok(conn) => {
                    tracing::info!(
                        max_connections = config.db_pool_max_connections,
                        min_connections = config.db_pool_min_connections,
                        attempt,
                        "database pool initialized"
                    );
                    return Ok(Self {
                        conn,
                        max_connections: config.db_pool_max_connections,
                    });
                }
                Err(err) => {
                    last_err = err.to_string();
                    if attempt < 3 {
                        let backoff_ms = 500 * attempt;
                        tracing::warn!(attempt, backoff_ms, error = %err, "database connect failed; retrying");
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                    }
                }
            }
        }
        Err(AppError::Database(format!(
            "pool connect failed after 3 attempts: {last_err}"
        )))
    }

    /// Borrow the pooled [`DatabaseConnection`].
    #[must_use]
    pub fn conn(&self) -> &DatabaseConnection {
        &self.conn
    }

    /// Configured maximum connections.
    #[must_use]
    pub const fn max_connections(&self) -> u32 {
        self.max_connections
    }

    /// Execute a lightweight readiness ping against the pool.
    pub async fn ping(&self) -> AppResult<()> {
        self.conn
            .ping()
            .await
            .map_err(|e| AppError::Unavailable(format!("db ping failed: {e}")))
    }

    /// Construct a disconnected [`DbPool`] for offline HTTP router unit tests that exercise
    /// in-memory fake ports (`InMemoryCache`, `InMemoryJobStore`, `InMemoryBlobStore`, etc.).
    #[doc(hidden)]
    #[must_use]
    pub fn disconnected_for_tests() -> Self {
        Self {
            conn: DatabaseConnection::default(),
            max_connections: 1,
        }
    }
}

/// Bounded Redis/Valkey connection pool.
#[derive(Clone)]
pub struct RedisPool {
    pool: DeadPoolRedis,
    timeout: Duration,
    max_size: usize,
}

impl RedisPool {
    /// Build a bounded Redis/Valkey pool from [`AppConfig`].
    pub fn connect(config: &AppConfig) -> AppResult<Self> {
        let mut cfg = RedisConfig::from_url(config.redis_url.clone());
        cfg.pool = Some(deadpool_redis::PoolConfig {
            max_size: config.redis_pool_max_size,
            timeouts: deadpool_redis::Timeouts {
                wait: Some(Duration::from_secs(config.redis_pool_timeout_secs)),
                create: Some(Duration::from_secs(config.redis_pool_timeout_secs)),
                recycle: Some(Duration::from_secs(config.redis_pool_timeout_secs)),
            },
            ..Default::default()
        });
        let pool = cfg
            .create_pool(Some(Runtime::Tokio1))
            .map_err(|e| AppError::Cache(format!("redis pool init failed: {e}")))?;

        tracing::info!(
            max_size = config.redis_pool_max_size,
            "redis pool initialized"
        );
        Ok(Self {
            pool,
            timeout: Duration::from_secs(config.redis_pool_timeout_secs),
            max_size: config.redis_pool_max_size,
        })
    }

    /// Borrow a pooled Redis connection.
    pub async fn get(&self) -> AppResult<deadpool_redis::Connection> {
        tokio::time::timeout(self.timeout, self.pool.get())
            .await
            .map_err(|_| AppError::Unavailable("redis pool acquire timeout".to_string()))?
            .map_err(|e| AppError::Unavailable(format!("redis pool acquire failed: {e}")))
    }

    /// Configured pool max size.
    #[must_use]
    pub const fn max_size(&self) -> usize {
        self.max_size
    }
}

/// Pooled HTTP client enforcing timeouts, connection reuse, SSRF guards, and egress proxy routing.
#[derive(Clone)]
pub struct HttpClientPool {
    internal_client: reqwest::Client,
    external_client: reqwest::Client,
    proxied: bool,
}

fn push_url_host(hosts: &mut BTreeSet<String>, raw_url: &str) {
    if let Ok(parsed) = reqwest::Url::parse(raw_url)
        && let Some(host) = parsed.host_str()
    {
        let trimmed = host.trim().trim_matches(|c| c == '[' || c == ']');
        if !trimmed.is_empty() {
            hosts.insert(trimmed.to_string());
        }
    }
}

fn build_dynamic_no_proxy(config: &AppConfig) -> String {
    let mut hosts = BTreeSet::new();
    for name in [
        &config.api_gateway_name,
        &config.event_worker_name,
        &config.ml_service_name,
        &config.migrator_name,
        &config.ui_name,
        &config.scaffold_demo_name,
        &config.factory_control_name,
    ] {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            hosts.insert(trimmed.to_string());
        }
    }
    for fixed in [
        "openbao",
        "tempo",
        "prometheus",
        "alertmanager",
        "db",
        "redis",
        "nats",
        "ollama",
        "localhost",
        "127.0.0.1",
        "::1",
    ] {
        hosts.insert(fixed.to_string());
    }
    for raw_url in [
        config.openbao_addr.as_str(),
        config.ml_service_url.as_str(),
        config.llm_base_url.as_str(),
        config.database_url.as_str(),
        config.redis_url.as_str(),
        config.nats_url.as_str(),
    ] {
        push_url_host(&mut hosts, raw_url);
    }
    hosts.into_iter().collect::<Vec<_>>().join(",")
}

fn is_disallowed_external_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64 // CGNAT 100.64/10
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_disallowed_external_ip(IpAddr::V4(mapped));
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg0 & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (seg0 & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

/// Reqwest DNS resolver enforcing SSRF IP checks at dial time (prevents DNS-rebinding TOCTOU).
struct SsrfGuardResolver;

impl reqwest::dns::Resolve for SsrfGuardResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            type BoxErr = Box<dyn std::error::Error + Send + Sync>;
            let addrs =
                tokio::net::lookup_host((host.as_str(), 0))
                    .await
                    .map_err(|e| -> BoxErr {
                        Box::new(std::io::Error::new(
                            e.kind(),
                            format!("ssrf dns lookup failed for '{host}': {e}"),
                        ))
                    })?;
            let allowed: Vec<SocketAddr> = addrs.collect();
            if allowed.is_empty() {
                let err: BoxErr = Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("ssrf dns lookup returned no addresses for '{host}'"),
                ));
                return Err(err);
            }
            if allowed
                .iter()
                .any(|addr| is_disallowed_external_ip(addr.ip()))
            {
                let err: BoxErr = Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("outbound host '{host}' resolved to a disallowed private/loopback IP"),
                ));
                return Err(err);
            }
            let iter: reqwest::dns::Addrs = Box::new(allowed.into_iter());
            Ok(iter)
        })
    }
}

/// Validate an outbound external URL against SSRF (scheme + private/loopback/link-local/metadata IPs).
///
/// Fails closed when DNS resolution fails unless `allow_unresolved_for_proxy` is `true`
/// (used when an egress forward proxy handles external DNS).
pub async fn validate_external_url_with_proxy(
    raw_url: &str,
    require_https: bool,
    allow_unresolved_for_proxy: bool,
) -> AppResult<reqwest::Url> {
    let parsed = reqwest::Url::parse(raw_url.trim())
        .map_err(|e| AppError::Validation(format!("invalid external url: {e}")))?;
    match parsed.scheme() {
        "https" => {}
        "http" if !require_https => {}
        other => {
            return Err(AppError::Validation(format!(
                "disallowed url scheme '{other}'"
            )));
        }
    }
    let Some(host) = parsed.host_str() else {
        return Err(AppError::Validation(
            "external url missing host".to_string(),
        ));
    };
    let clean_host = host.trim_matches(|c| c == '[' || c == ']');
    if clean_host.eq_ignore_ascii_case("localhost")
        || clean_host.ends_with(".local")
        || clean_host.ends_with(".internal")
    {
        return Err(AppError::Forbidden(
            "outbound requests to internal/local hosts are blocked".to_string(),
        ));
    }
    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        if is_disallowed_external_ip(ip) {
            return Err(AppError::Forbidden(
                "outbound requests to private or loopback IP addresses are blocked".to_string(),
            ));
        }
        return Ok(parsed);
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    match tokio::net::lookup_host((clean_host, port)).await {
        Ok(addrs) => {
            let mut saw_addr = false;
            for addr in addrs {
                saw_addr = true;
                if is_disallowed_external_ip(addr.ip()) {
                    return Err(AppError::Forbidden(
                        "outbound url resolves to a private or loopback IP address".to_string(),
                    ));
                }
            }
            if !saw_addr && !allow_unresolved_for_proxy {
                return Err(AppError::Forbidden(
                    "outbound url did not resolve to any public IP address".to_string(),
                ));
            }
        }
        Err(err) => {
            if !allow_unresolved_for_proxy {
                return Err(AppError::Forbidden(format!(
                    "outbound url DNS lookup failed (fail-closed): {err}"
                )));
            }
        }
    }
    Ok(parsed)
}

/// Validate an outbound external URL against SSRF (fail-closed on DNS errors).
pub async fn validate_external_url(raw_url: &str, require_https: bool) -> AppResult<reqwest::Url> {
    validate_external_url_with_proxy(raw_url, require_https, false).await
}

impl HttpClientPool {
    /// Construct pooled internal + SSRF-hardened external HTTP clients from [`AppConfig`].
    pub fn build(config: &AppConfig) -> AppResult<Self> {
        let mut internal_builder = reqwest::Client::builder()
            .pool_max_idle_per_host(config.http_pool_max_idle_per_host)
            .pool_idle_timeout(Duration::from_secs(config.http_pool_idle_timeout_secs))
            .connect_timeout(Duration::from_secs(config.http_connect_timeout_secs))
            .timeout(Duration::from_secs(config.http_request_timeout_secs));

        let mut external_builder = reqwest::Client::builder()
            .pool_max_idle_per_host(config.http_pool_max_idle_per_host)
            .pool_idle_timeout(Duration::from_secs(config.http_pool_idle_timeout_secs))
            .connect_timeout(Duration::from_secs(config.http_connect_timeout_secs))
            .timeout(Duration::from_secs(config.http_request_timeout_secs))
            .redirect(reqwest::redirect::Policy::none());

        if let Some(ca_path) = config.openbao_ca_cert_path.as_deref()
            && !ca_path.trim().is_empty()
        {
            let pem = std::fs::read(ca_path.trim()).map_err(|e| {
                AppError::Config(format!(
                    "failed to read OPENBAO_CA_CERT_PATH '{ca_path}': {e}"
                ))
            })?;
            let certs = reqwest::Certificate::from_pem_bundle(&pem).map_err(|e| {
                AppError::Config(format!("invalid OPENBAO_CA_CERT_PATH PEM '{ca_path}': {e}"))
            })?;
            if certs.is_empty() {
                return Err(AppError::Config(format!(
                    "OPENBAO_CA_CERT_PATH '{ca_path}' contained no PEM certificates"
                )));
            }
            for cert in certs {
                internal_builder = internal_builder.add_root_certificate(cert);
            }
        }

        let mut proxied = false;
        if let Some(proxy_url) = config.egress_proxy_url.as_deref()
            && !proxy_url.trim().is_empty()
        {
            let internal_hosts = build_dynamic_no_proxy(config);
            let internal_proxy = reqwest::Proxy::all(proxy_url)
                .map_err(|e| AppError::Config(format!("invalid egress proxy url: {e}")))?
                .no_proxy(reqwest::NoProxy::from_string(&internal_hosts));
            let external_proxy = reqwest::Proxy::all(proxy_url)
                .map_err(|e| AppError::Config(format!("invalid egress proxy url: {e}")))?;
            internal_builder = internal_builder.proxy(internal_proxy);
            external_builder = external_builder.proxy(external_proxy);
            proxied = true;
        } else {
            external_builder = external_builder.dns_resolver(Arc::new(SsrfGuardResolver));
        }

        let internal_client = internal_builder
            .build()
            .map_err(|e| AppError::Internal(format!("internal http pool build failed: {e}")))?;
        let external_client = external_builder
            .build()
            .map_err(|e| AppError::Internal(format!("external http pool build failed: {e}")))?;

        tracing::info!(
            max_idle_per_host = config.http_pool_max_idle_per_host,
            egress_proxied = proxied,
            "http client pool initialized"
        );
        Ok(Self {
            internal_client,
            external_client,
            proxied,
        })
    }

    /// Borrow the underlying pooled internal [`reqwest::Client`] (allows internal service hosts).
    #[must_use]
    pub fn client(&self) -> &reqwest::Client {
        &self.internal_client
    }

    /// Borrow the SSRF-hardened external [`reqwest::Client`] (disables redirects; always uses egress proxy when set).
    #[must_use]
    pub fn external_client(&self) -> &reqwest::Client {
        &self.external_client
    }

    /// Whether outbound traffic routes through the configured egress proxy container.
    #[must_use]
    pub const fn is_proxied(&self) -> bool {
        self.proxied
    }
}

/// Round-robin pool of NATS JetStream connections for high-throughput event I/O.
#[derive(Clone)]
pub struct QueuePool {
    clients: Arc<Vec<async_nats::Client>>,
    cursor: Arc<AtomicUsize>,
}

impl QueuePool {
    /// Open `nats_pool_size` managed connections to NATS JetStream with startup retries.
    pub async fn connect(config: &AppConfig) -> AppResult<Self> {
        let mut clients = Vec::with_capacity(config.nats_pool_size);
        for idx in 0..config.nats_pool_size {
            let mut connected = None;
            let mut last_err = String::new();
            for attempt in 1..=3_u64 {
                match async_nats::connect(&config.nats_url).await {
                    Ok(client) => {
                        connected = Some(client);
                        break;
                    }
                    Err(err) => {
                        last_err = err.to_string();
                        if attempt < 3 {
                            let backoff_ms = 500 * attempt;
                            tracing::warn!(idx, attempt, backoff_ms, error = %err, "nats connect failed; retrying");
                            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        }
                    }
                }
            }
            let client = connected.ok_or_else(|| {
                AppError::Queue(format!(
                    "nats connection {idx} failed after 3 attempts: {last_err}"
                ))
            })?;
            clients.push(client);
        }
        tracing::info!(pool_size = clients.len(), "nats queue pool initialized");
        Ok(Self {
            clients: Arc::new(clients),
            cursor: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Acquire the next pooled NATS client via lock-free round-robin selection.
    #[must_use]
    pub fn client(&self) -> &async_nats::Client {
        let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % self.clients.len();
        &self.clients[idx]
    }

    /// Build a JetStream context over a pooled client.
    #[must_use]
    pub fn jetstream(&self) -> jetstream::Context {
        jetstream::new(self.client().clone())
    }

    /// Number of pooled connections.
    #[must_use]
    pub fn size(&self) -> usize {
        self.clients.len()
    }

    /// Check whether all pooled clients are currently connected.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.clients
            .iter()
            .all(|c| c.connection_state() == async_nats::connection::State::Connected)
    }
}

/// Bounded semaphore-backed pool preventing unbounded async task fan-out.
#[derive(Clone)]
pub struct AsyncTaskPool {
    semaphore: Arc<Semaphore>,
    max_concurrency: usize,
}

impl AsyncTaskPool {
    /// Create a bounded async concurrency pool.
    #[must_use]
    pub fn new(max_concurrency: usize) -> Self {
        let bounded = max_concurrency.max(1);
        Self {
            semaphore: Arc::new(Semaphore::new(bounded)),
            max_concurrency: bounded,
        }
    }

    /// Maximum concurrent async operations allowed.
    #[must_use]
    pub const fn max_concurrency(&self) -> usize {
        self.max_concurrency
    }

    /// Currently available concurrency slots.
    #[must_use]
    pub fn available(&self) -> usize {
        self.semaphore.available_permits()
    }

    /// Execute `fut` while holding a bounded concurrency permit, updating the gauge on acquire & drop.
    pub async fn run_bounded<F, T>(&self, fut: F) -> AppResult<T>
    where
        F: Future<Output = T>,
    {
        struct GaugeGuard<'a> {
            pool: &'a AsyncTaskPool,
            permit: Option<tokio::sync::SemaphorePermit<'a>>,
        }
        impl Drop for GaugeGuard<'_> {
            fn drop(&mut self) {
                // Drop the permit before reading `available()` so cancellation never leaves a stale gauge.
                drop(self.permit.take());
                metrics::gauge!("app_async_pool_available").set(self.pool.available() as f64);
            }
        }
        let permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| AppError::Unavailable("async task pool closed".to_string()))?;
        metrics::gauge!("app_async_pool_available").set(self.available() as f64);
        let _guard = GaugeGuard {
            pool: self,
            permit: Some(permit),
        };
        Ok(fut.await)
    }

    /// Execute `fut` with a bounded concurrency permit AND wall-clock timeout.
    pub async fn run_bounded_timeout<F, T>(&self, timeout: Duration, fut: F) -> AppResult<T>
    where
        F: Future<Output = T>,
    {
        self.run_bounded(async {
            tokio::time::timeout(timeout, fut)
                .await
                .map_err(|_| AppError::Unavailable("async task timed out".to_string()))
        })
        .await?
    }
}

/// Bounded, batched async writer pool providing backpressure and graceful flush on shutdown.
pub struct WritePool<T: Send + 'static> {
    tx: mpsc::Sender<T>,
    worker: JoinHandle<AppResult<()>>,
}

impl<T: Send + 'static> WritePool<T> {
    /// Spawn a batched writer task consuming from a bounded channel.
    pub fn spawn<F, Fut>(
        capacity: usize,
        batch_size: usize,
        flush_interval: Duration,
        mut flush_fn: F,
    ) -> Self
    where
        F: FnMut(Vec<T>) -> Fut + Send + 'static,
        Fut: Future<Output = AppResult<()>> + Send,
    {
        let (tx, mut rx) = mpsc::channel::<T>(capacity.max(1));
        let max_batch = batch_size.max(1);
        let safe_interval = flush_interval.max(Duration::from_millis(10));

        let worker = tokio::spawn(async move {
            let mut buffer = Vec::with_capacity(max_batch);
            let mut tick = tokio::time::interval(safe_interval);
            tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
            let mut last_drain_err: Option<AppError> = None;

            loop {
                tokio::select! {
                    maybe_item = rx.recv() => {
                        match maybe_item {
                            Some(item) => {
                                buffer.push(item);
                                if buffer.len() >= max_batch {
                                    let batch = std::mem::replace(&mut buffer, Vec::with_capacity(max_batch));
                                    let len = batch.len();
                                    if let Err(err) = flush_fn(batch).await {
                                        metrics::counter!("write_pool_dropped_total").increment(len as u64);
                                        tracing::error!(error = %err, dropped = len, "write pool batch flush failed");
                                    }
                                }
                            }
                            None => {
                                if !buffer.is_empty() {
                                    let len = buffer.len();
                                    if let Err(err) = flush_fn(buffer).await {
                                        metrics::counter!("write_pool_dropped_total").increment(len as u64);
                                        tracing::error!(error = %err, dropped = len, "write pool final drain failed");
                                        last_drain_err = Some(err);
                                    }
                                }
                                break;
                            }
                        }
                    }
                    _ = tick.tick() => {
                        if !buffer.is_empty() {
                            let batch = std::mem::replace(&mut buffer, Vec::with_capacity(max_batch));
                            let len = batch.len();
                            if let Err(err) = flush_fn(batch).await {
                                metrics::counter!("write_pool_dropped_total").increment(len as u64);
                                tracing::error!(error = %err, dropped = len, "write pool interval flush failed");
                            }
                        }
                    }
                }
            }
            match last_drain_err {
                Some(err) => Err(err),
                None => Ok(()),
            }
        });

        Self { tx, worker }
    }

    /// Submit one item to the bounded writer pool, returning ownership on backpressure or close.
    pub async fn submit_or_return(&self, item: T, timeout: Duration) -> Result<(), (T, AppError)> {
        match tokio::time::timeout(timeout, self.tx.reserve()).await {
            Ok(Ok(permit)) => {
                permit.send(item);
                Ok(())
            }
            Ok(Err(_)) => Err((item, AppError::Unavailable("write pool closed".to_string()))),
            Err(_) => Err((
                item,
                AppError::Unavailable("write pool backpressure timeout".to_string()),
            )),
        }
    }

    /// Submit one item to the bounded writer pool with backpressure timeout.
    pub async fn submit(&self, item: T, timeout: Duration) -> AppResult<()> {
        self.submit_or_return(item, timeout)
            .await
            .map_err(|(_, err)| err)
    }

    /// Close the channel and wait until all queued items have been flushed.
    pub async fn shutdown(self) -> AppResult<()> {
        drop(self.tx);
        self.worker
            .await
            .map_err(|e| AppError::Internal(format!("write pool join failed: {e}")))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn async_task_pool_bounds_concurrency() {
        let pool = AsyncTaskPool::new(2);
        assert_eq!(pool.max_concurrency(), 2);
        let val = pool.run_bounded(async { 42 }).await;
        assert_eq!(val.ok(), Some(42));
        assert_eq!(pool.available(), 2);
    }

    #[tokio::test]
    async fn write_pool_batches_and_flushes_on_shutdown() {
        let flushed = Arc::new(Mutex::new(Vec::<u32>::new()));
        let flushed_clone = Arc::clone(&flushed);
        let pool = WritePool::spawn(16, 2, Duration::from_secs(5), move |batch| {
            let store = Arc::clone(&flushed_clone);
            async move {
                if let Ok(mut guard) = store.lock() {
                    guard.extend(batch);
                }
                Ok(())
            }
        });

        for i in 1..=3 {
            let res = pool.submit(i, Duration::from_secs(1)).await;
            assert!(res.is_ok());
        }
        assert!(pool.shutdown().await.is_ok());
        let values = flushed.lock().map(|g| g.clone()).unwrap_or_default();
        assert_eq!(values, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn write_pool_submit_or_return_returns_item_on_timeout() {
        let (release_tx, release_rx) = tokio::sync::watch::channel(false);
        let pool = WritePool::spawn(1, 1, Duration::from_secs(60), move |_batch| {
            let mut rx = release_rx.clone();
            async move {
                let _ = rx.wait_for(|v| *v).await;
                Ok(())
            }
        });
        assert!(
            pool.submit_or_return(10_u32, Duration::from_secs(1))
                .await
                .is_ok()
        );
        // Wait briefly so worker pulls item 10 and blocks, then fill channel capacity=1.
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(
            pool.submit_or_return(20_u32, Duration::from_secs(1))
                .await
                .is_ok()
        );
        let err = pool
            .submit_or_return(30_u32, Duration::from_millis(30))
            .await
            .expect_err("full pool should time out");
        assert_eq!(err.0, 30_u32);
        let _ = release_tx.send(true);
        assert!(pool.shutdown().await.is_ok());
    }

    #[test]
    fn http_client_pool_builds_with_egress_proxy_and_no_proxy() {
        let mut cfg = AppConfig::for_tests();
        cfg.egress_proxy_url = Some("http://egress:3128".to_string());
        let pool = HttpClientPool::build(&cfg).expect("http pool builds");
        assert!(pool.is_proxied());
        let no_proxy = build_dynamic_no_proxy(&cfg);
        assert!(no_proxy.contains("::1"));
        assert!(no_proxy.contains(&cfg.api_gateway_name));
    }

    #[tokio::test]
    async fn validate_external_url_blocks_loopback_and_private_ips() {
        assert!(
            validate_external_url("http://127.0.0.1:8200/v1/sys/health", false)
                .await
                .is_err()
        );
        assert!(
            validate_external_url("http://169.254.169.254/latest/meta-data", false)
                .await
                .is_err()
        );
        assert!(
            validate_external_url("http://10.0.0.1/secret", false)
                .await
                .is_err()
        );
        assert!(
            validate_external_url("http://example.com/hook", true)
                .await
                .is_err()
        );
        assert!(
            validate_external_url("http://localhost:3000/api", false)
                .await
                .is_err()
        );
        assert!(
            validate_external_url("https://nonexistent.invalid.tld.example/", true)
                .await
                .is_err()
        );
        assert!(
            validate_external_url_with_proxy(
                "https://nonexistent.invalid.tld.example/",
                true,
                true
            )
            .await
            .is_ok()
        );
    }
}
