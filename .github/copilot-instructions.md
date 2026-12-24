# GitHub Copilot Instructions

Follow [AGENTS.md](../AGENTS.md) for all architecture, lifecycle, pooling, documentation, and testing rules.

- Bootstrap context via `cargo factory context --task "<goal>" --budget 4000`, `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Pure Rust monorepo (`crates/*` libraries first, `services/*` thin microservices; never cross-import services).
- Only free open-source dependencies (verified via `cargo deny` and `deny.toml`).
- All external clients (DB, Redis/Valkey, HTTP egress, NATS, async tasks, batched writes, logging) MUST go through `crates/app-pools`.
- Reuse `app-auth` (enforced on `/api/*`), `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- All HTTP endpoints MUST be OpenAPI 3.1 compliant via `utoipa` and `utoipa-axum`; run `make contracts` when routes change.
- No `unwrap()`, `expect()`, or `panic!()` in production code; return `AppResult<T>` / `ApiError`.
- Keep `.env.example` synced with `AppConfig` and sync local `.env` non-destructively via `cargo factory env-sync`.
- Follow [docs/ENGINEERING_GUIDELINES.md](../docs/ENGINEERING_GUIDELINES.md) (caching jitter/bounds, PG pool budget, SQL transactions, no raw `std::env::var` or UI `fetch()`).
- Always update docs in the same commit as code/config/infra changes (enforced by `./scripts/check-docs-freshness.sh` + `.githooks/pre-commit`).
- Research existing symbols via CodeGraph before writing new code; track tasks in Beads (`bd`).
