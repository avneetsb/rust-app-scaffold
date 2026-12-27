//! Layered, validated configuration loaded from defaults, optional TOML, and environment variables.

use app_core::{AppError, AppResult, SecretString};
use figment::{
    Figment,
    providers::{Env, Format, Serialized, Toml},
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Root configuration aggregate shared by all workspace microservices.
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    /// Logical monorepo / project name propagated to logs, OpenAPI, UI, and containers.
    pub project_name: String,
    /// Logical name of the current microservice instance.
    pub service_name: String,
    /// Configured name for the API gateway microservice.
    pub api_gateway_name: String,
    /// Configured name for the event worker microservice.
    pub event_worker_name: String,
    /// Configured name for the ML service microservice.
    pub ml_service_name: String,
    /// Configured name for the migrator microservice.
    pub migrator_name: String,
    /// Configured name for the UI microservice.
    pub ui_name: String,
    /// Configured name for the throwaway Scaffold Demo microservice.
    pub scaffold_demo_name: String,

    /// Service environment (`development`, `staging`, `production`).
    pub app_env: String,
    /// Structured log level filter (e.g. `info`, `debug`).
    pub app_log_level: String,
    /// Log output format (`json` or `pretty`).
    pub app_log_format: String,
    /// Bounded buffer lines for async non-blocking log worker pool.
    pub app_log_buffer_lines: usize,
    /// Whether non-blocking log pool drops lines under extreme backpressure.
    pub app_log_lossy: bool,

    /// HTTP bind address for `api-gateway`.
    pub api_gateway_bind: String,
    /// HTTP bind address for `ml-service`.
    pub ml_service_bind: String,
    /// Metrics bind address for `event-worker`.
    pub event_worker_metrics_bind: String,
    /// HTTP bind address for `scaffold-demo`.
    pub scaffold_demo_bind: String,
    /// Optional OpenTelemetry OTLP HTTP endpoint (e.g. `http://tempo:4318/v1/traces`).
    pub otel_exporter_otlp_endpoint: Option<String>,

    /// Database connection & pool settings.
    pub database_url: String,
    /// Maximum database pool connections.
    pub db_pool_max_connections: u32,
    /// Minimum idle database pool connections.
    pub db_pool_min_connections: u32,
    /// Database connect timeout in seconds.
    pub db_pool_connect_timeout_secs: u64,
    /// Database acquire timeout in seconds.
    pub db_pool_acquire_timeout_secs: u64,
    /// Database idle timeout in seconds.
    pub db_pool_idle_timeout_secs: u64,
    /// Database max connection lifetime in seconds.
    pub db_pool_max_lifetime_secs: u64,

    /// Redis/Valkey cache connection & pool settings.
    pub redis_url: String,
    /// Maximum Redis pool size.
    pub redis_pool_max_size: usize,
    /// Redis acquire/command timeout in seconds.
    pub redis_pool_timeout_secs: u64,
    /// Default cache TTL in seconds.
    pub redis_default_ttl_secs: u64,

    /// NATS JetStream URL.
    pub nats_url: String,
    /// Number of pooled NATS connections.
    pub nats_pool_size: usize,
    /// Primary JetStream stream name.
    pub nats_stream_name: String,
    /// Durable consumer name for `event-worker`.
    pub nats_consumer_name: String,

    /// Dedicated secret manager (OpenBao) address.
    pub openbao_addr: String,
    /// Dedicated secret manager token (redacted on Debug/Display).
    pub openbao_token: SecretString,
    /// KVv2 mount path in OpenBao.
    pub openbao_mount_path: String,
    /// Prefix path inside KVv2 mount.
    pub openbao_secret_prefix: String,
    /// Local secret cache TTL in seconds.
    pub openbao_cache_ttl_secs: u64,
    /// Fail startup when `OPENBAO_HYDRATE=true` and hydration cannot reach OpenBao.
    pub openbao_hydrate_required: bool,
    /// Optional PEM CA certificate path for internal OpenBao TLS verification.
    pub openbao_ca_cert_path: Option<String>,

    /// Optional egress forward proxy URL (e.g. `http://egress:3128`).
    pub egress_proxy_url: Option<String>,
    /// Maximum idle pooled HTTP connections per host.
    pub http_pool_max_idle_per_host: usize,
    /// HTTP idle connection timeout in seconds.
    pub http_pool_idle_timeout_secs: u64,
    /// HTTP connect timeout in seconds.
    pub http_connect_timeout_secs: u64,
    /// HTTP total request timeout in seconds.
    pub http_request_timeout_secs: u64,
    /// HTTP server-side handler request timeout in seconds.
    pub http_server_timeout_secs: u64,
    /// Trust proxy-supplied `X-Forwarded-For` headers for client IP rate limiting.
    /// Enable only when deployed behind a trusted reverse proxy (e.g. Caddy ingress).
    pub trust_proxy_headers: bool,

    /// Maximum concurrent tasks in the bounded async operation pool.
    pub async_pool_max_concurrency: usize,
    /// Bounded channel capacity for batched write pool.
    pub write_pool_channel_capacity: usize,
    /// Batch size for batched write pool.
    pub write_pool_batch_size: usize,
    /// Flush interval in milliseconds for batched write pool.
    pub write_pool_flush_interval_ms: u64,

    /// Default ML model name.
    pub ml_model_default: String,
    /// Embedding vector dimension (must match pgvector column dimension).
    pub ml_embedding_dim: usize,
    /// Internal ML service base URL.
    pub ml_service_url: String,

    /// Single-owner auth username.
    pub owner_username: String,
    /// Single-owner auth password (redacted; dev convenience — prefer `OWNER_PASSWORD_HASH` in prod).
    pub owner_password: SecretString,
    /// Optional Argon2id PHC password hash (`OWNER_PASSWORD_HASH`); takes precedence over `owner_password`.
    pub owner_password_hash: Option<SecretString>,
    /// Personal API key accepted via `X-API-Key` header (redacted).
    pub owner_api_key: SecretString,
    /// HMAC signing secret for session tokens (redacted).
    pub auth_signing_key: SecretString,
    /// Monotonic session version; bump to revoke all active browser sessions immediately.
    pub auth_session_version: u32,
    /// Session token TTL in seconds.
    pub auth_session_ttl_secs: u64,
    /// Optional explicit override for session cookie `Secure` flag (`None` defaults to `is_production()`).
    pub auth_cookie_secure: Option<bool>,
    /// Whether services hydrate runtime secrets from OpenBao KVv2 on startup.
    pub openbao_hydrate: bool,
    /// Retention horizon (days) for monthly `telemetry_events` partitions.
    pub telemetry_retention_days: u32,
    /// Local directory for `app-storage` blob files (backed by Docker volume).
    pub storage_local_dir: String,
    /// Optional `ntfy` push topic URL (e.g. `https://ntfy.sh/my-private-topic`).
    pub notify_ntfy_url: Option<String>,
    /// Optional outbound webhook URL (Discord/Telegram/Slack/custom).
    pub notify_webhook_url: Option<String>,
    /// Optional HMAC secret for signing outbound webhooks.
    pub notify_webhook_secret: Option<SecretString>,
    /// Optional dedicated HMAC secret for verifying inbound webhooks (`WEBHOOK_SIGNING_SECRET`).
    pub webhook_signing_secret: Option<SecretString>,

    /// Default LLM provider (`ollama`, `openai`, `openai_compatible`, `anthropic`, `memory`).
    pub llm_provider: String,
    /// Base URL for the configured LLM provider endpoint.
    pub llm_base_url: String,
    /// Default LLM model identifier.
    pub llm_model: String,
    /// Optional API key for cloud/authenticated LLM providers (redacted).
    pub llm_api_key: Option<SecretString>,
    /// Maximum LLM requests allowed per minute by the client-side rate limiter.
    pub llm_rate_limit_rpm: u32,
    /// Dedicated per-request timeout (seconds) for LLM provider calls.
    pub llm_request_timeout_secs: u64,

    /// Configured name for the opt-in Factory Studio control plane microservice.
    pub factory_control_name: String,
    /// HTTP bind address for `factory-control`.
    pub factory_control_bind: String,
    /// Workspace root path mounted inside `factory-control`.
    pub factory_workspace_dir: String,
    /// Whether `factory-control` is allowed to write compiled spec files to the workspace.
    pub factory_allow_write: bool,
}

#[derive(Debug, Serialize)]
struct DefaultConfig<'a> {
    project_name: &'a str,
    service_name: &'a str,
    api_gateway_name: &'a str,
    event_worker_name: &'a str,
    ml_service_name: &'a str,
    migrator_name: &'a str,
    ui_name: &'a str,
    scaffold_demo_name: &'a str,
    app_env: &'a str,
    app_log_level: &'a str,
    app_log_format: &'a str,
    app_log_buffer_lines: usize,
    app_log_lossy: bool,
    api_gateway_bind: &'a str,
    ml_service_bind: &'a str,
    event_worker_metrics_bind: &'a str,
    scaffold_demo_bind: &'a str,
    otel_exporter_otlp_endpoint: Option<&'a str>,
    database_url: &'a str,
    db_pool_max_connections: u32,
    db_pool_min_connections: u32,
    db_pool_connect_timeout_secs: u64,
    db_pool_acquire_timeout_secs: u64,
    db_pool_idle_timeout_secs: u64,
    db_pool_max_lifetime_secs: u64,
    redis_url: &'a str,
    redis_pool_max_size: usize,
    redis_pool_timeout_secs: u64,
    redis_default_ttl_secs: u64,
    nats_url: &'a str,
    nats_pool_size: usize,
    nats_stream_name: &'a str,
    nats_consumer_name: &'a str,
    openbao_addr: &'a str,
    openbao_token: &'a str,
    openbao_mount_path: &'a str,
    openbao_secret_prefix: &'a str,
    openbao_cache_ttl_secs: u64,
    openbao_hydrate_required: bool,
    openbao_ca_cert_path: Option<&'a str>,
    egress_proxy_url: Option<&'a str>,
    http_pool_max_idle_per_host: usize,
    http_pool_idle_timeout_secs: u64,
    http_connect_timeout_secs: u64,
    http_request_timeout_secs: u64,
    http_server_timeout_secs: u64,
    trust_proxy_headers: bool,
    async_pool_max_concurrency: usize,
    write_pool_channel_capacity: usize,
    write_pool_batch_size: usize,
    write_pool_flush_interval_ms: u64,
    ml_model_default: &'a str,
    ml_embedding_dim: usize,
    ml_service_url: &'a str,
    owner_username: &'a str,
    owner_password: &'a str,
    owner_password_hash: Option<&'a str>,
    owner_api_key: &'a str,
    auth_signing_key: &'a str,
    auth_session_version: u32,
    auth_session_ttl_secs: u64,
    auth_cookie_secure: Option<bool>,
    openbao_hydrate: bool,
    telemetry_retention_days: u32,
    storage_local_dir: &'a str,
    notify_ntfy_url: Option<&'a str>,
    notify_webhook_url: Option<&'a str>,
    notify_webhook_secret: Option<&'a str>,
    webhook_signing_secret: Option<&'a str>,
    llm_provider: &'a str,
    llm_base_url: &'a str,
    llm_model: &'a str,
    llm_api_key: Option<&'a str>,
    llm_rate_limit_rpm: u32,
    llm_request_timeout_secs: u64,
    factory_control_name: &'a str,
    factory_control_bind: &'a str,
    factory_workspace_dir: &'a str,
    factory_allow_write: bool,
}

impl Default for DefaultConfig<'static> {
    fn default() -> Self {
        Self {
            project_name: "rust-app-scaffold",
            service_name: "app",
            api_gateway_name: "api-gateway",
            event_worker_name: "event-worker",
            ml_service_name: "ml-service",
            migrator_name: "migrator",
            ui_name: "ui",
            scaffold_demo_name: "scaffold-demo",
            app_env: "development",
            app_log_level: "info",
            app_log_format: "json",
            app_log_buffer_lines: 8192,
            app_log_lossy: false,
            api_gateway_bind: "0.0.0.0:3000",
            ml_service_bind: "0.0.0.0:3001",
            event_worker_metrics_bind: "0.0.0.0:9092",
            scaffold_demo_bind: "0.0.0.0:3002",
            otel_exporter_otlp_endpoint: None,
            database_url: "postgres://app:change-me-in-openbao@db:5432/appdb",
            db_pool_max_connections: 16,
            db_pool_min_connections: 4,
            db_pool_connect_timeout_secs: 5,
            db_pool_acquire_timeout_secs: 5,
            db_pool_idle_timeout_secs: 300,
            db_pool_max_lifetime_secs: 1800,
            redis_url: "redis://redis:6379/0",
            redis_pool_max_size: 16,
            redis_pool_timeout_secs: 3,
            redis_default_ttl_secs: 300,
            nats_url: "nats://nats:4222",
            nats_pool_size: 4,
            nats_stream_name: "APP_EVENTS",
            nats_consumer_name: "event-worker",
            openbao_addr: "http://openbao:8200",
            openbao_token: "dev-root-token-change-in-prod",
            openbao_mount_path: "secret",
            openbao_secret_prefix: "app",
            openbao_cache_ttl_secs: 60,
            openbao_hydrate_required: false,
            openbao_ca_cert_path: None,
            egress_proxy_url: None,
            http_pool_max_idle_per_host: 16,
            http_pool_idle_timeout_secs: 90,
            http_connect_timeout_secs: 5,
            http_request_timeout_secs: 15,
            http_server_timeout_secs: 30,
            trust_proxy_headers: false,
            async_pool_max_concurrency: 64,
            write_pool_channel_capacity: 1024,
            write_pool_batch_size: 64,
            write_pool_flush_interval_ms: 250,
            ml_model_default: "baseline-embed-v1",
            ml_embedding_dim: 16,
            ml_service_url: "http://ml-service:3001",
            owner_username: "owner",
            owner_password: "change-me-owner-pass",
            owner_password_hash: None,
            owner_api_key: "dev-owner-api-key-change-me",
            auth_signing_key: "dev-auth-signing-key-change-in-prod",
            auth_session_version: 1,
            auth_session_ttl_secs: 86_400,
            auth_cookie_secure: None,
            openbao_hydrate: false,
            telemetry_retention_days: 90,
            storage_local_dir: "/data/blobs",
            notify_ntfy_url: None,
            notify_webhook_url: None,
            notify_webhook_secret: None,
            webhook_signing_secret: None,
            llm_provider: "ollama",
            llm_base_url: "http://ollama:11434",
            llm_model: "qwen3:30b-a3b",
            llm_api_key: None,
            llm_rate_limit_rpm: 60,
            llm_request_timeout_secs: 120,
            factory_control_name: "factory-control",
            factory_control_bind: "0.0.0.0:3099",
            factory_workspace_dir: "/workspace",
            factory_allow_write: false,
        }
    }
}

impl AppConfig {
    /// Load raw configuration from defaults, optional TOML file, and environment variables
    /// WITHOUT running [`Self::validate`]. Use this when hydrating secrets from OpenBao
    /// prior to validation.
    pub fn load_raw(config_path: Option<&Path>) -> AppResult<Self> {
        let mut figment = Figment::from(Serialized::defaults(DefaultConfig::default()));
        if let Some(path) = config_path
            && path.exists()
        {
            figment = figment.merge(Toml::file(path));
        }
        figment
            .merge(Env::raw().lowercase(true))
            .extract()
            .map_err(|e| AppError::Config(e.to_string()))
    }

    /// Load raw configuration from defaults and environment variables without validating.
    pub fn from_env_raw() -> AppResult<Self> {
        Self::load_raw(None)
    }

    /// Load configuration from built-in defaults, optional TOML file, and environment variables.
    pub fn load(config_path: Option<&Path>) -> AppResult<Self> {
        let cfg = Self::load_raw(config_path)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Load configuration using defaults and environment variables only.
    pub fn from_env() -> AppResult<Self> {
        Self::load(None)
    }

    /// Build a deterministic test configuration purely from built-in defaults without
    /// reading live host environment variables.
    #[must_use]
    pub fn for_tests() -> Self {
        let figment = Figment::from(Serialized::defaults(DefaultConfig::default()));
        match figment.extract::<Self>() {
            Ok(cfg) => cfg,
            Err(_) => Self {
                project_name: "rust-app-scaffold".to_string(),
                service_name: "app".to_string(),
                api_gateway_name: "api-gateway".to_string(),
                event_worker_name: "event-worker".to_string(),
                ml_service_name: "ml-service".to_string(),
                migrator_name: "migrator".to_string(),
                ui_name: "ui".to_string(),
                scaffold_demo_name: "scaffold-demo".to_string(),
                app_env: "development".to_string(),
                app_log_level: "info".to_string(),
                app_log_format: "json".to_string(),
                app_log_buffer_lines: 8192,
                app_log_lossy: false,
                api_gateway_bind: "0.0.0.0:3000".to_string(),
                ml_service_bind: "0.0.0.0:3001".to_string(),
                event_worker_metrics_bind: "0.0.0.0:9092".to_string(),
                scaffold_demo_bind: "0.0.0.0:3002".to_string(),
                otel_exporter_otlp_endpoint: None,
                database_url: "postgres://app:change-me-in-openbao@db:5432/appdb".to_string(),
                db_pool_max_connections: 16,
                db_pool_min_connections: 4,
                db_pool_connect_timeout_secs: 5,
                db_pool_acquire_timeout_secs: 5,
                db_pool_idle_timeout_secs: 300,
                db_pool_max_lifetime_secs: 1800,
                redis_url: "redis://redis:6379/0".to_string(),
                redis_pool_max_size: 16,
                redis_pool_timeout_secs: 3,
                redis_default_ttl_secs: 300,
                nats_url: "nats://nats:4222".to_string(),
                nats_pool_size: 4,
                nats_stream_name: "APP_EVENTS".to_string(),
                nats_consumer_name: "event-worker".to_string(),
                openbao_addr: "http://openbao:8200".to_string(),
                openbao_token: SecretString::new("dev-root-token-change-in-prod"),
                openbao_mount_path: "secret".to_string(),
                openbao_secret_prefix: "app".to_string(),
                openbao_cache_ttl_secs: 60,
                openbao_hydrate_required: false,
                openbao_ca_cert_path: None,
                egress_proxy_url: None,
                http_pool_max_idle_per_host: 16,
                http_pool_idle_timeout_secs: 90,
                http_connect_timeout_secs: 5,
                http_request_timeout_secs: 15,
                http_server_timeout_secs: 30,
                trust_proxy_headers: false,
                async_pool_max_concurrency: 64,
                write_pool_channel_capacity: 1024,
                write_pool_batch_size: 64,
                write_pool_flush_interval_ms: 250,
                ml_model_default: "baseline-embed-v1".to_string(),
                ml_embedding_dim: 16,
                ml_service_url: "http://ml-service:3001".to_string(),
                owner_username: "owner".to_string(),
                owner_password: SecretString::new("change-me-owner-pass"),
                owner_password_hash: None,
                owner_api_key: SecretString::new("dev-owner-api-key-change-me"),
                auth_signing_key: SecretString::new("dev-auth-signing-key-change-in-prod"),
                auth_session_version: 1,
                auth_session_ttl_secs: 86_400,
                auth_cookie_secure: None,
                openbao_hydrate: false,
                telemetry_retention_days: 90,
                storage_local_dir: "/data/blobs".to_string(),
                notify_ntfy_url: None,
                notify_webhook_url: None,
                notify_webhook_secret: None,
                webhook_signing_secret: None,
                llm_provider: "ollama".to_string(),
                llm_base_url: "http://ollama:11434".to_string(),
                llm_model: "qwen3:30b-a3b".to_string(),
                llm_api_key: None,
                llm_rate_limit_rpm: 60,
                llm_request_timeout_secs: 120,
                factory_control_name: "factory-control".to_string(),
                factory_control_bind: "0.0.0.0:3099".to_string(),
                factory_workspace_dir: "/workspace".to_string(),
                factory_allow_write: false,
            },
        }
    }

    /// Returns `true` when `APP_ENV` is `production` (case-insensitive).
    #[must_use]
    pub fn is_production(&self) -> bool {
        self.app_env.eq_ignore_ascii_case("production")
    }

    /// Returns `true` when `APP_ENV` is `staging` (case-insensitive).
    #[must_use]
    pub fn is_staging(&self) -> bool {
        self.app_env.eq_ignore_ascii_case("staging")
    }

    /// Returns whether session cookies should carry the `Secure` attribute.
    #[must_use]
    pub fn session_cookie_secure(&self) -> bool {
        self.auth_cookie_secure
            .unwrap_or_else(|| self.is_production())
    }

    /// Enforce invariants on pool sizing, timeouts, ML dimensions, and environment secrets.
    /// Collects all validation issues at once so operators can fix every misconfiguration in one pass.
    pub fn validate(&self) -> AppResult<()> {
        const MIN_SECRET_LEN: usize = 24;
        let mut errors: Vec<String> = Vec::new();

        if self.project_name.trim().is_empty() || self.service_name.trim().is_empty() {
            errors.push("PROJECT_NAME and SERVICE_NAME must be non-empty".to_string());
        }
        let env_lc = self.app_env.to_ascii_lowercase();
        if !matches!(env_lc.as_str(), "development" | "staging" | "production") {
            errors.push(format!(
                "APP_ENV='{}' is invalid; expected development | staging | production",
                self.app_env
            ));
        }
        let fmt_lc = self.app_log_format.to_ascii_lowercase();
        if !matches!(fmt_lc.as_str(), "json" | "pretty") {
            errors.push(format!(
                "APP_LOG_FORMAT='{}' is invalid; expected json | pretty",
                self.app_log_format
            ));
        }
        if self.db_pool_max_connections == 0 {
            errors.push("DB_POOL_MAX_CONNECTIONS must be > 0".to_string());
        }
        if self.db_pool_max_connections > 64 {
            errors.push(
                "DB_POOL_MAX_CONNECTIONS must be <= 64 to protect single-machine PostgreSQL max_connections=100"
                    .to_string(),
            );
        }
        if self.db_pool_connect_timeout_secs == 0
            || self.db_pool_acquire_timeout_secs == 0
            || self.redis_pool_timeout_secs == 0
            || self.redis_default_ttl_secs == 0
            || self.http_connect_timeout_secs == 0
            || self.http_request_timeout_secs == 0
            || self.http_server_timeout_secs == 0
            || self.llm_request_timeout_secs == 0
        {
            errors.push("pool/HTTP/LLM timeouts and default TTLs must be > 0 seconds".to_string());
        }
        if self.db_pool_min_connections > self.db_pool_max_connections {
            errors
                .push("DB_POOL_MIN_CONNECTIONS cannot exceed DB_POOL_MAX_CONNECTIONS".to_string());
        }
        if self.redis_pool_max_size == 0 {
            errors.push("REDIS_POOL_MAX_SIZE must be > 0".to_string());
        }
        if self.nats_pool_size == 0 {
            errors.push("NATS_POOL_SIZE must be > 0".to_string());
        }
        if self.app_log_buffer_lines == 0 {
            errors.push("APP_LOG_BUFFER_LINES must be > 0".to_string());
        }
        if self.async_pool_max_concurrency == 0 {
            errors.push("ASYNC_POOL_MAX_CONCURRENCY must be > 0".to_string());
        }
        if self.http_pool_max_idle_per_host == 0 {
            errors.push("HTTP_POOL_MAX_IDLE_PER_HOST must be > 0".to_string());
        }
        if self.write_pool_channel_capacity == 0
            || self.write_pool_batch_size == 0
            || self.write_pool_flush_interval_ms == 0
        {
            errors.push(
                "WRITE_POOL_CHANNEL_CAPACITY, WRITE_POOL_BATCH_SIZE, and WRITE_POOL_FLUSH_INTERVAL_MS must be > 0"
                    .to_string(),
            );
        }
        if self.auth_session_ttl_secs == 0 {
            errors.push("AUTH_SESSION_TTL_SECS must be > 0".to_string());
        }
        if self.telemetry_retention_days == 0 {
            errors.push("TELEMETRY_RETENTION_DAYS must be > 0".to_string());
        }
        if self.ml_embedding_dim == 0 {
            errors.push("ML_EMBEDDING_DIM must be > 0".to_string());
        }
        if self.llm_provider.trim().is_empty() || self.llm_base_url.trim().is_empty() {
            errors.push("LLM_PROVIDER and LLM_BASE_URL must be non-empty".to_string());
        }
        if self.llm_rate_limit_rpm == 0 {
            errors.push("LLM_RATE_LIMIT_RPM must be > 0".to_string());
        }

        if self.is_production() || self.is_staging() {
            let check_secret = |errs: &mut Vec<String>,
                                name: &str,
                                val: &str,
                                defaults: &[&str]| {
                let trimmed = val.trim();
                if trimmed.is_empty()
                    || trimmed.len() < MIN_SECRET_LEN
                    || defaults.contains(&trimmed)
                {
                    errs.push(format!(
                        "{name} must be non-empty, non-default, and >= {MIN_SECRET_LEN} chars in staging/production (run: cargo factory env-sync)"
                    ));
                }
            };
            check_secret(
                &mut errors,
                "OPENBAO_TOKEN",
                self.openbao_token.expose(),
                &["dev-root-token-change-in-prod"],
            );
            check_secret(
                &mut errors,
                "OWNER_API_KEY",
                self.owner_api_key.expose(),
                &["dev-owner-api-key-change-me"],
            );
            check_secret(
                &mut errors,
                "AUTH_SIGNING_KEY",
                self.auth_signing_key.expose(),
                &["dev-auth-signing-key-change-in-prod"],
            );
            if let Some(wh) = self.webhook_signing_secret.as_ref() {
                check_secret(
                    &mut errors,
                    "WEBHOOK_SIGNING_SECRET",
                    wh.expose(),
                    &["change-me"],
                );
            } else {
                errors.push(format!(
                    "WEBHOOK_SIGNING_SECRET must be set and >= {MIN_SECRET_LEN} chars in staging/production"
                ));
            }
            if self
                .notify_webhook_url
                .as_deref()
                .is_some_and(|u| !u.trim().is_empty())
            {
                match self.notify_webhook_secret.as_ref() {
                    Some(s) => check_secret(
                        &mut errors,
                        "NOTIFY_WEBHOOK_SECRET",
                        s.expose(),
                        &["change-me"],
                    ),
                    None => errors.push(
                        "NOTIFY_WEBHOOK_SECRET must be set when NOTIFY_WEBHOOK_URL is configured in staging/production".to_string(),
                    ),
                }
            }
            if self.database_url.contains("change-me-in-openbao") {
                errors.push(
                    "DATABASE_URL must use a non-default password in staging/production"
                        .to_string(),
                );
            }
        }

        if self.is_production() {
            let has_valid_hash = self
                .owner_password_hash
                .as_ref()
                .is_some_and(|h| h.expose().starts_with("$argon2id$"));
            if !has_valid_hash {
                errors.push(
                    "OWNER_PASSWORD_HASH must be a valid $argon2id$ PHC hash in production (run: cargo factory hash-password)"
                        .to_string(),
                );
            }
            if !self
                .openbao_addr
                .trim()
                .to_ascii_lowercase()
                .starts_with("https://")
            {
                errors.push(
                    "OPENBAO_ADDR must use https:// in production (run: ./scripts/init-openbao-prod.sh)"
                        .to_string(),
                );
            }
            if self.factory_allow_write {
                errors
                    .push("FACTORY_ALLOW_WRITE must be false when APP_ENV=production".to_string());
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(AppError::Config(format!(
                "configuration validation failed ({} error(s)):\n- {}",
                errors.len(),
                errors.join("\n- ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_loads_and_validates() {
        let cfg = AppConfig::for_tests();
        assert!(cfg.validate().is_ok());
        assert!(cfg.db_pool_max_connections >= cfg.db_pool_min_connections);
        assert!(cfg.nats_pool_size >= 1);
    }

    #[test]
    fn invalid_pool_bounds_are_rejected() {
        let mut cfg = AppConfig::for_tests();
        cfg.db_pool_min_connections = cfg.db_pool_max_connections + 1;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn production_rejects_dev_openbao_token() {
        let mut cfg = AppConfig::for_tests();
        cfg.app_env = "production".to_string();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn production_rejects_all_default_and_empty_secrets() {
        let base = || {
            let mut cfg = AppConfig::for_tests();
            cfg.app_env = "production".to_string();
            cfg.openbao_addr = "https://openbao:8200".to_string();
            cfg.openbao_token = SecretString::new("a1b2c3d4e5f6g7h8i9j0k1l2m3n4");
            cfg.owner_password_hash =
                Some(SecretString::new("$argon2id$v=19$m=19456,t=2,p=1$fake"));
            cfg.owner_api_key = SecretString::new("k1k2k3k4k5k6k7k8k9k0k1k2k3k4");
            cfg.auth_signing_key = SecretString::new("s1s2s3s4s5s6s7s8s9s0s1s2s3s4");
            cfg.webhook_signing_secret = Some(SecretString::new("w1w2w3w4w5w6w7w8w9w0w1w2w3w4"));
            cfg.database_url = "postgres://app:r1r2r3r4r5r6r7r8r9r0@db:5432/appdb".to_string();
            cfg
        };
        assert!(base().validate().is_ok());

        let mut c = base();
        c.owner_api_key = SecretString::new("");
        assert!(c.validate().is_err());

        let mut c = base();
        c.auth_signing_key = SecretString::new("short");
        assert!(c.validate().is_err());

        let mut c = base();
        c.owner_password_hash = None;
        assert!(c.validate().is_err());

        let mut c = base();
        c.openbao_addr = "http://openbao:8200".to_string();
        assert!(c.validate().is_err());

        let mut c = base();
        c.factory_allow_write = true;
        assert!(c.validate().is_err());

        let mut c = base();
        c.app_env = "Production".to_string();
        c.owner_api_key = SecretString::new("");
        assert!(c.validate().is_err());

        let mut c = base();
        c.database_url = "postgres://app:change-me-in-openbao@db:5432/appdb".to_string();
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_excessive_db_pool_and_zero_timeouts() {
        let mut c = AppConfig::for_tests();
        c.db_pool_max_connections = 65;
        assert!(c.validate().is_err());

        let mut c = AppConfig::for_tests();
        c.db_pool_acquire_timeout_secs = 0;
        assert!(c.validate().is_err());

        let mut c = AppConfig::for_tests();
        c.redis_default_ttl_secs = 0;
        assert!(c.validate().is_err());

        let mut c = AppConfig::for_tests();
        c.http_request_timeout_secs = 0;
        assert!(c.validate().is_err());

        let mut c = AppConfig::for_tests();
        c.write_pool_flush_interval_ms = 0;
        assert!(c.validate().is_err());
    }
}
