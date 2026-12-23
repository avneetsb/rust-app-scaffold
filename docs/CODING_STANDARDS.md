# Coding Standards

- **Workspace Lints:** `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `dbg_macro = "deny"`, `missing_docs = "warn"`.
- **Principles:** DRY, KISS, YAGNI, SOLID — prefer extending existing helpers in `crates/*`.
- **Errors:** Use `app_core::AppError` and `AppResult<T>`. Never leak secrets or raw SQL errors externally.
- **Secrets:** Wrap sensitive values in `SecretString`.
- **Pooling:** All external I/O, async fan-out, log buffering, and batched writes go through `crates/app-pools`.
- **Observability:** Emit structured `tracing` events with correlation IDs.
- **API:** Every HTTP endpoint must expose OpenAPI 3.1 metadata via `utoipa`.
