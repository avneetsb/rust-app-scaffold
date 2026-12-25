# GitHub Copilot Instructions

Follow [AGENTS.md](../AGENTS.md) for all architecture, lifecycle, pooling, branch governance, documentation, and testing rules.

- Bootstrap context via `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST v4), `cargo factory graph`, the 20-tool MCP v2 server (`./scripts/mcp-stdio.sh`), `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Pure Rust `1.100.1` monorepo (23 `crates/*` libraries first, 6 thin `services/*`; never cross-import services).
- Only free open-source dependencies (verified via `cargo deny` and `deny.toml`).
- All external clients (DB, Redis/Valkey, HTTP egress, NATS, async tasks, batched writes, logging) MUST go through `crates/app-pools`.
- Reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-llm`, `app-io`, `app-audit`, `app-webhooks`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- All HTTP endpoints MUST be OpenAPI 3.1 compliant via `utoipa` and `utoipa-axum`; run `make contracts` when routes change.
- No `unwrap()`, `expect()`, or `panic!()` in production code; return `AppResult<T>` / `ApiError`.
- Keep `.env.example` synced with `AppConfig` and sync local `.env` non-destructively via `cargo factory env-sync`.
- Follow [docs/ENGINEERING_GUIDELINES.md](../docs/ENGINEERING_GUIDELINES.md) and update docs in the same commit (`./scripts/check-docs-freshness.sh --staged`).
- `main` is strictly PR-only (zero bypass, squash-only linear history). Use `cargo factory tx begin <slug> --from-origin` -> `cargo factory tx pr`; include `Guardrail-Change: <reason>` when modifying protected guardrail files.
- Verify with `./scripts/check-all.sh` and `cargo factory verify --json` (Verifier v4).
