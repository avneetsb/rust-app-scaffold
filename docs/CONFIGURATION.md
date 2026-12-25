# Configuration

Configuration is managed exclusively by `crates/app-config` (`AppConfig`) using `figment` with strict startup validation and automated drift detection against [../.env.example](../.env.example).

## Configuration Precedence & Sync Flow

```mermaid
flowchart LR
  Defaults["1. Safe Rust Defaults (AppConfig)"] --> Toml["2. Optional TOML Config"]
  Toml --> EnvFile["3. .env File (Non-Destructive Sync)"]
  EnvFile --> EnvVars["4. Container Environment Overrides"]
  EnvVars --> OpenBao["5. OpenBao KVv2 Runtime Secrets"]
  OpenBao --> Validate{"AppConfig::validate()"}
  Validate -- "APP_ENV=production + dev secret" --> Panic["Fail Fast at Boot"]
  Validate -- "Valid" --> Boot["Start Pooled Services"]
  Example[".env.example"] -. "cargo factory env-sync" .-> EnvFile
  Example -. "arch-tests check" .-> Defaults
```

## Non-Destructive `.env` Sync

Whenever new configuration keys are added to `.env.example` or `AppConfig`:

```bash
make env-sync                     # appends ONLY missing keys; never overwrites user values
cargo factory env-sync --check    # CI-safe drift check (skips missing .env unless --require-env)
cargo factory doctor              # reports .env sync status alongside container health
```

An architecture test (`env_example_covers_all_app_config_fields` in `crates/arch-tests`) guarantees every `AppConfig` field appears in `.env.example`.

## Key Configuration Groups

| Group | Variables | Notes |
|-------|-----------|-------|
| **Naming** | `PROJECT_NAME`, `API_GATEWAY_NAME`, `EVENT_WORKER_NAME`, `ML_SERVICE_NAME`, `MIGRATOR_NAME`, `UI_NAME`, `SCAFFOLD_DEMO_NAME` | Propagates to Docker, logs, OpenAPI & UI |
| **Network** | `INGRESS_HTTP_PORT`, `INGRESS_HTTPS_PORT`, `API_GATEWAY_BIND`, `ML_SERVICE_BIND`, `SCAFFOLD_DEMO_BIND`, `HTTP_EGRESS_PROXY_URL` | Internal services stay on `internal: true` |
| **Data & Pools** | `DATABASE_URL`, `DB_POOL_*`, `REDIS_URL`, `REDIS_POOL_*`, `NATS_URL`, `NATS_POOL_SIZE`, `WRITE_POOL_*`, `ASYNC_POOL_MAX_CONCURRENCY` | All enforced by `crates/app-pools` |
| **Auth & Secrets** | `OPENBAO_ADDR`, `OPENBAO_TOKEN`, `OPENBAO_HYDRATE`, `OWNER_USERNAME`, `OWNER_PASSWORD` / `OWNER_PASSWORD_HASH`, `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, `AUTH_SESSION_VERSION`, `AUTH_SESSION_TTL_SECS` | Production prefers Argon2id `OWNER_PASSWORD_HASH` (via `cargo factory hash-password`) & rejects default dev values |
| **Storage & Notify** | `STORAGE_LOCAL_DIR`, `NOTIFY_NTFY_URL`, `NOTIFY_WEBHOOK_URL`, `NOTIFY_WEBHOOK_SECRET` | `blobs_data` mounted at `/data/blobs`; Envoy supports HTTPS `CONNECT` allowlist |
| **Observability** | `OTEL_EXPORTER_OTLP_ENDPOINT` (empty in lean mode), `GRAFANA_ADMIN_USER`, `GRAFANA_ADMIN_PASSWORD`, `GRAFANA_ANONYMOUS_ENABLED`, `TELEMETRY_RETENTION_DAYS`, `APP_LOG_*` | Anonymous Grafana disabled by default; ops routes gated via Caddy `forward_auth` |

## Startup Validation Invariants

- `0 < db_pool_min_connections <= db_pool_max_connections <= 64` (protects single-machine PG `max_connections=100`; default `16`)
- `db_pool_connect_timeout_secs > 0`, `db_pool_acquire_timeout_secs > 0`, `redis_pool_timeout_secs > 0`, `redis_default_ttl_secs > 0`, `http_connect_timeout_secs > 0`, `http_request_timeout_secs > 0`
- `redis_pool_max_size > 0`, `nats_pool_size > 0`
- `app_log_buffer_lines > 0`, `async_pool_max_concurrency > 0`
- `write_pool_channel_capacity > 0`, `write_pool_batch_size > 0`
- `APP_ENV=production` rejects all default dev secrets (`OPENBAO_TOKEN`, `OWNER_PASSWORD`, `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, and `DATABASE_URL` containing `change-me-in-openbao`).
- Every `${VAR}` referenced in `compose.yaml` and every `AppConfig` field must appear in `.env.example` (enforced by `crates/arch-tests`).
