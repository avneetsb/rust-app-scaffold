# GitHub Copilot Instructions

Follow [AGENTS.md](../AGENTS.md) for all architecture, lifecycle, pooling, documentation, and testing rules.

- Pure Rust monorepo (`crates/*` libraries first, `services/*` thin microservices).
- Only free open-source dependencies (verified via `cargo deny` and `deny.toml`).
- All external clients (DB, Redis/Valkey, HTTP egress, NATS, async tasks, batched writes, logging) MUST go through `crates/app-pools`.
- All HTTP endpoints MUST be OpenAPI 3.1 compliant via `utoipa` and `utoipa-axum`.
- No `unwrap()`, `expect()`, or `panic!()` in production code; return `AppResult<T>` / `ApiError`.
- Research existing symbols via CodeGraph before writing new code; track tasks in Beads (`bd`).
