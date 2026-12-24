# Coding Standards

All coding standards are enforced automatically via compiler lints, `crates/arch-tests`, and `./scripts/check-all.sh`.

## Core Rules

- **Workspace Lints:** `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `todo = "deny"`, `unimplemented = "deny"`, `await_holding_lock = "deny"`, `exit = "deny"`, `dbg_macro = "deny"`, `large_futures = "warn"`, `missing_docs = "warn"`.
- **Caching:** Always use `app_cache::get_or_load_json` with positive TTL, ±10% jitter, and `<= 1 MiB` values; never run `KEYS`/`FLUSHALL`/`FLUSHDB`.
- **Config & Env:** Never call `std::env::var` outside `app-config`, `xtask`, `arch-tests`, or tests.
- **Principles:** DRY, KISS, YAGNI, SOLID — always extend existing helpers in `crates/*` instead of duplicating. See [ENGINEERING_GUIDELINES.md](ENGINEERING_GUIDELINES.md) for the full 10-area matrix.
- **Errors:** Use `app_core::AppError` and `AppResult<T>`. Never leak secrets, tokens, or raw SQL errors externally.
- **Secrets:** Wrap sensitive values in `SecretString`. Production config rejects all 5 default dev secrets.
- **Pooling & Resilience:** All external I/O, async fan-out, log buffering, and batched writes go through `crates/app-pools` (with startup retries and `no_proxy`).
- **Observability & Shutdown:** Wrap every HTTP router with `app_http::observe_router` and use `app_http::shutdown_signal` for `SIGINT` + `SIGTERM`.
- **API & UI Contracts:** Annotate every HTTP endpoint with `utoipa`; regenerate `contracts/openapi/*.json` and `ui/src/generated/*.d.ts` via `make contracts`. UI calls go through typed `ui/src/lib/api.ts` helpers (never raw `fetch()`).
- **Database Transactions:** Wrap multi-row writes in SeaORM transactions and govern schema changes strictly in `crates/app-migrations`.
