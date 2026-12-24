# Engineering Guidelines & Pitfall Enforcement

This guide codifies the **10 core engineering disciplines** for this repository and maps every rule to the **automated gate** that prevents regressions as the codebase grows.

## Enforcement Architecture

```mermaid
flowchart LR
  Dev["Developer / AI Agent"] --> Hook[".githooks/pre-commit (docs-freshness, check-docs, policy-proxy)"]
  Hook --> Local["make check (scripts/check-all.sh)"]
  Local --> Arch["arch-tests + check-architecture.sh"]
  Local --> Clippy["Cargo.toml Lints + clippy -D warnings"]
  Local --> Deny["cargo-deny --all-features (OSS + advisories)"]
  Local --> Docs["check-docs.sh + check-docs-freshness.sh"]
  Local --> CI["GitHub Actions (CI + Security + Wiki Sync)"]
```

## 1. Caching Implementation & Efficient Caching (`crates/app-cache`)

- **Cache-Aside via `get_or_load_json`:** Always prefer `app_cache::get_or_load_json(cache, key, base_ttl_secs, loader)` over manual `get -> load -> set`. It records `cache_ops_total{op, result}`, degrades gracefully on cache failures with `tracing::warn!`, and applies stampede-safe jitter.
- **Mandatory Positive TTL & Stampede Jitter:** `ttl_secs == 0` is rejected (`validate_cache_write`). `jittered_ttl(base_secs)` spreads expirations by ±10% to prevent thundering herds.
- **Bounded Payloads:** Values larger than `MAX_CACHE_VALUE_BYTES` (`1 MiB`) are rejected before touching Valkey/Redis.
- **Namespaced Keys:** Use `PooledRedisCache::new(pool, service_name)` so services never collide in keyspace.
- **Forbidden Commands:** `FLUSHALL`, `FLUSHDB`, and `cmd("KEYS")` are blocked workspace-wide by `arch-tests::no_dangerous_redis_commands`.
- **In-Memory Fakes Enforce TTL:** `InMemoryCache` stores expiration instants and lazily evicts expired keys so unit tests catch TTL bugs.

```mermaid
flowchart LR
  Req["Read Request"] --> Get["CacheStore::get_json(key)"]
  Get -- "Hit" --> Hit["cache_ops_total{result=hit}"] --> Ret["Return Cached T"]
  Get -- "Miss / Error" --> Load["Run Source Loader (DB / Upstream)"]
  Load --> Jitter["jittered_ttl(base_secs) (±10%)"]
  Jitter --> Validate["validate_cache_write (ttl>0, <=1 MiB)"]
  Validate --> Set["set_json (warn-only on failure)"] --> Ret2["Return Fresh T"]
```

## 2. Connection Pooling (`crates/app-pools`)

- **Single Constructor Rule:** Never call `reqwest::Client::new/builder`, `reqwest::get`, `reqwest::blocking::*`, `Database::connect`, `PgPoolOptions::new`, `async_nats::connect`, `redis::Client::open`, `deadpool_redis::Config::from_url`, or `sqlx::PgPool::connect` outside `crates/app-pools`.
- **Single-Machine PostgreSQL Budget:** Default `DB_POOL_MAX_CONNECTIONS=16` (4 DB services × 16 = 64 < PostgreSQL `max_connections=100`). `AppConfig::validate()` rejects values `> 64`.
- **Startup Retries & `no_proxy`:** `DbPool::connect` and `QueuePool::connect` retry 3 times with backoff; `HttpClientPool::build` bypasses Envoy for internal Compose service DNS names.
- **Non-Zero Timeouts:** `AppConfig::validate()` rejects `0` for DB connect/acquire, Redis timeout/default TTL, and HTTP connect/request timeouts.

## 3. Coding Practices (Workspace Lints)

- `Cargo.toml` enforces `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `todo = "deny"`, `unimplemented = "deny"`, `await_holding_lock = "deny"`, `exit = "deny"`, `dbg_macro = "deny"`, and `large_futures = "warn"`.
- **Typed Errors & Redaction:** Return `AppResult<T>` / `ApiError`. Wrap secrets in `SecretString`. Never leak SQL, tokens, or stack traces in `ErrorBody`.
- **Centralized Config:** Never call `std::env::var` outside `crates/app-config`, `crates/xtask`, `crates/arch-tests`, or tests.
- **Typed UI Client:** UI components under `ui/src/components/*.tsx` must call helpers in `ui/src/lib/api.ts` (never raw `fetch()`).

## 4. Architecture & Hexagonal Boundaries

- **Acyclic DAG:** `app-core` has zero I/O or internal deps; `crates/*` never depend on `services/*`; `services/*` never cross-import each other.
- **HTTP Service Contract:** Every HTTP service wires `app_http::observe_router`, `app_auth::require_auth`, `app_http::shutdown_signal`, `app_telemetry::init`, `/metrics`, and `--dump-openapi`.
- **Private Crates:** Every internal `crates/*/Cargo.toml` and `services/*/Cargo.toml` sets `publish = false` for `cargo-deny`.

## 5. Database & Schema Design (`crates/app-migrations`, `crates/app-db`)

- **Governed Migrations:** Every `crates/app-migrations/src/m*.rs` must be declared, registered in `Migrator::migrations()`, implement both `up()` and `down()`, and be documented in `docs/MIGRATION.md`.
- **SQL Safety:** `execute_unprepared(` is restricted to `crates/app-migrations/`. Never interpolate `format!` into `Statement::from_sql_and_values`.
- **Atomicity:** Multi-statement mutations (`insert_telemetry_batch`, `SeaOrmJobStore::mark_completed`, `SeaOrmJobStore::mark_failed`) run inside SeaORM transactions (`db.conn().begin()`).
- **Schema Standards:** Use `UUIDv7` primary keys, `TIMESTAMPTZ` UTC timestamps, B-tree indexes for lookup/sort paths, BRIN for partitioned time-series, HNSW for `pgvector` embeddings, bounded pagination (`PageRequest::MAX_PER_PAGE = 100`), and `\COPY (SELECT * FROM ...) TO ...` for partitioned exports.

## 6. Config Drift Prevention

- Every `AppConfig` field must appear in `.env.example` (`arch-tests::env_example_covers_all_app_config_fields`).
- Every `${VAR}` in `compose.yaml` must appear in `.env.example` (`arch-tests::compose_env_vars_exist_in_env_example`).
- Local `.env` is synced non-destructively via `cargo factory env-sync` and checked in `make check` / `cargo factory doctor`.

## 7. Design Patterns & Usage Guidelines

| Pattern | Canonical Location | Rule |
|---------|-------------------|------|
| **Hexagonal Ports & Adapters** | `CacheStore`, `EventPublisher`, `SecretProvider`, `BlobStore`, `Notifier`, `AuthProvider`, `JobStore` | Define trait + prod adapter + in-memory fake together |
| **Repository** | `app_db::ItemRepository` | Keep SQL/SeaORM queries out of HTTP handlers |
| **Strategy / Registry** | `app_ml::ModelRegistry`, `app_jobs::JobRegistry` | Register new models/handlers without changing orchestrators |
| **Newtype / Redaction** | `app_core::SecretString` | Always wrap passwords, tokens, API keys, and signing keys |
| **Resilience** | `app_resilience::{RateLimiter, CircuitBreaker, check_or_store_idempotency}` | Protect public mutations and flaky upstreams |
| **RAII Guard** | `app_telemetry::LogPoolGuard` | Hold in `main()` until graceful shutdown completes |

## 8. Refactoring Guidelines

1. Query CodeGraph (`codegraph query/explore/impact`) before touching shared code.
2. Create a safety checkpoint with `cargo factory snapshot` (revert with `cargo factory undo` if needed).
3. Respect safe-edit blast radius (`./scripts/policy-proxy.sh`, set `POLICY_ALLOW_LARGE=1` only for planned refactors).
4. Prefer Strangler Fig / additive changes over big-bang rewrites; never hand-edit `@generated` files (`ui/src/generated/*.d.ts`).
5. Re-run `make contracts` and `make check` after structural changes.

## 9. Testing Guidelines

- Every library crate under `crates/app-*` (excluding `app-migrations`, `app-testkit`, `app-telemetry`) must include `#[cfg(test)]` unit tests (`arch-tests::all_library_crates_contain_unit_tests`).
- Use in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `RecordingNotifier`) for fast deterministic tests.
- Cover error paths, bounds/validation, TTL expiry, and cancellation alongside happy paths.
- Validate end-to-end flows against the running stack via `POST /demo/api/v1/demo/run-e2e`.

## 10. Performance & Benchmarking Guidelines

- Run Criterion benchmarks (`make bench` / `cargo check --workspace --benches`) for hot paths such as `crates/app-ml/benches/similarity.rs`.
- Release profile in `Cargo.toml` enables `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, and `panic = "abort"`.
- Enforce bounded concurrency (`AsyncTaskPool`), bounded batching (`WritePool`), bounded HTTP bodies (`2 MiB`), bounded cache entries (`1 MiB`), and bounded log buffers (`APP_LOG_BUFFER_LINES`).
- Never block Tokio worker threads with synchronous HTTP (`reqwest::blocking`), `std::thread::sleep`, or unbounded loops.

## Automated Enforcement Matrix

| Guideline | Enforced By |
|-----------|-------------|
| Caching TTL/size/commands | `crates/app-cache`, `arch-tests::no_dangerous_redis_commands` |
| Pooling & timeouts | `scripts/check-architecture.sh`, `AppConfig::validate()` |
| Coding lints & `std::env::var` | `Cargo.toml` `[workspace.lints.clippy]`, `arch-tests::no_raw_env_var_outside_config` |
| Hexagonal & HTTP contracts | `arch-tests` DAG + service wiring tests, CI OpenAPI drift check |
| DB safety & migrations | `arch-tests::no_format_sql_injection_in_statement_calls`, `arch-tests::all_migrations_registered_and_reversible` |
| Config drift | `arch-tests::env_example_covers_all_app_config_fields`, `arch-tests::compose_env_vars_exist_in_env_example`, `cargo factory env-sync --check` |
| Docs freshness & Mermaid | `scripts/check-docs.sh`, `scripts/check-docs-freshness.sh`, `.githooks/pre-commit` |
| UI API typing & theme | `arch-tests::ui_components_do_not_call_raw_fetch`, `ui-build` CI job |
| OSS licenses & security | `deny.toml` (`all-features = true`), `.github/workflows/security.yml`, `lint-infra` CI job |
| Testing & benchmarks | `arch-tests::all_library_crates_contain_unit_tests`, `cargo test --workspace`, `cargo check --workspace --benches` |
