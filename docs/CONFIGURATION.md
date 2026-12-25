# Configuration

Configuration is managed exclusively by `crates/app-config` (`AppConfig`) using `figment` with strict startup validation and automated drift detection against [../.env.example](../.env.example).

## Configuration Precedence & Sync Flow

```mermaid
flowchart LR
  Defaults["1. Safe Rust Defaults (AppConfig)"] --> Toml["2. Optional TOML Config"]
  Toml --> EnvFile["3. .env File (Non-Destructive Sync)"]
  EnvFile --> EnvVars["4. Container Environment Overrides"]
  EnvVars --> OpenBao["5. OpenBao KVv2 Runtime Secrets (Hydrated Across Services)"]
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

An architecture test (`env_example_covers_all_app_config_fields` in `crates/arch-tests`) guarantees every `AppConfig` field appears in `.env.example`, and `compose_prod_hardens_resources_and_profiles` validates `compose.prod.yaml` references.

## Key Configuration Groups

| Group | Variables | Notes |
|-------|-----------|-------|
| **Naming** | `PROJECT_NAME`, `API_GATEWAY_NAME`, `EVENT_WORKER_NAME`, `ML_SERVICE_NAME`, `MIGRATOR_NAME`, `UI_NAME`, `SCAFFOLD_DEMO_NAME`, `FACTORY_CONTROL_NAME` | Propagates to Docker, logs, OpenAPI & UI |
| **Network & Ingress** | `INGRESS_HTTP_PORT`, `INGRESS_HTTPS_PORT`, `API_GATEWAY_BIND`, `ML_SERVICE_BIND`, `SCAFFOLD_DEMO_BIND`, `EGRESS_PROXY_URL`, `HTTP_SERVER_TIMEOUT_SECS` | Internal services stay on `internal: true`; Envoy supports HTTPS `CONNECT` allowlist |
| **GHCR & Releases** | `GHCR_OWNER`, `GHCR_REPO`, `APP_VERSION` | Used by `compose.ghcr.yaml` (`make up-ghcr`) and `scripts/deploy-solo.sh --pull` |
| **Production Access** | `PUBLIC_DOMAIN`, `TS_AUTHKEY`, `TS_HOSTNAME` | Opt-in `--profile public` (Caddy Auto-TLS) and `--profile tailnet` (Tailscale Serve) |
| **Data & Pools** | `DATABASE_URL`, `DB_POOL_*`, `REDIS_URL`, `REDIS_POOL_*`, `NATS_URL`, `NATS_POOL_SIZE`, `WRITE_POOL_*`, `ASYNC_POOL_MAX_CONCURRENCY` | All enforced exclusively by `crates/app-pools` |
| **Auth, Secrets & Webhooks** | `OPENBAO_ADDR`, `OPENBAO_TOKEN`, `OPENBAO_HYDRATE`, `OPENBAO_HYDRATE_REQUIRED`, `OPENBAO_CA_CERT_PATH`, `OWNER_USERNAME`, `OWNER_PASSWORD` / `OWNER_PASSWORD_HASH`, `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, `AUTH_SESSION_VERSION`, `AUTH_SESSION_TTL_SECS`, `AUTH_COOKIE_SECURE`, `WEBHOOK_SIGNING_SECRET` | OpenBao hydrates **before** `AppConfig::validate()` across all services via `app_http::bootstrap_service_config`; inbound webhook verification never falls back to `OWNER_API_KEY` |
| **LLM & Factory Studio** | `LLM_PROVIDER`, `LLM_BASE_URL`, `LLM_MODEL`, `LLM_API_KEY`, `LLM_RATE_LIMIT_RPM`, `LLM_REQUEST_TIMEOUT_SECS`, `FACTORY_CONTROL_BIND`, `FACTORY_WORKSPACE_DIR`, `FACTORY_ALLOW_WRITE` | `LLM_PROVIDER=memory` runs offline deterministic fallback; `factory-control` refuses `APP_ENV=production`; default LLM timeout is 120s |
| **Storage & Notify** | `STORAGE_LOCAL_DIR`, `NOTIFY_NTFY_URL`, `NOTIFY_WEBHOOK_URL`, `NOTIFY_WEBHOOK_SECRET` | `blobs_data` mounted at `/data/blobs`; Alertmanager forwards alerts via `api-gateway` |
| **Observability & Retention** | `OTEL_EXPORTER_OTLP_ENDPOINT`, `GRAFANA_ADMIN_USER`, `GRAFANA_ADMIN_PASSWORD`, `GRAFANA_ANONYMOUS_ENABLED`, `TELEMETRY_RETENTION_DAYS`, `APP_LOG_*` | `event-worker` prunes `telemetry_events_YYYY_MM` partitions older than `TELEMETRY_RETENTION_DAYS` |

## Startup Validation Invariants

- `0 < db_pool_min_connections <= db_pool_max_connections <= 64` (protects single-machine PG `max_connections=100`; default `16`)
- `db_pool_connect_timeout_secs > 0`, `db_pool_acquire_timeout_secs > 0`, `redis_pool_timeout_secs > 0`, `redis_default_ttl_secs > 0`, `http_connect_timeout_secs > 0`, `http_request_timeout_secs > 0`
- `redis_pool_max_size > 0`, `nats_pool_size > 0`, `app_log_buffer_lines > 0`, `async_pool_max_concurrency > 0`
- `write_pool_channel_capacity > 0`, `write_pool_batch_size > 0`, `write_pool_flush_interval_ms > 0`, `http_server_timeout_secs > 0`, `llm_request_timeout_secs > 0`
- `APP_ENV` must be `development | staging | production` (case-insensitive); `staging`/`production` reject empty, default, or `< 24`-char secrets (`OPENBAO_TOKEN`, `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, `WEBHOOK_SIGNING_SECRET`, `NOTIFY_WEBHOOK_SECRET` when configured, and default `DATABASE_URL` password).
- `APP_ENV=production` additionally requires a valid `$argon2id$` `OWNER_PASSWORD_HASH`, `https://` `OPENBAO_ADDR`, and `FACTORY_ALLOW_WRITE=false`.
- Every `${VAR}` referenced in `compose.yaml` / `compose.prod.yaml` and every `AppConfig` field must appear in `.env.example` (enforced by `crates/arch-tests`).
