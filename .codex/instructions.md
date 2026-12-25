# Codex CLI Instructions

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Start with `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST v4), `cargo factory graph`, 20-tool MCP v2 (`./scripts/mcp-stdio.sh`), `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Respect crates-first DAG (23 `crates/*` -> 6 `services/*`; never cross-import services).
- Never bypass `crates/app-pools` for DB, Redis, HTTP, NATS, async concurrency, batched writes, or logging; reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-llm`, `app-io`, `app-audit`, `app-webhooks`, and `app_http::shutdown_signal`.
- `main` is strictly PR-only with zero bypass (squash-only linear history). Use `cargo factory tx begin <slug> --from-origin` -> `cargo factory tx pr` -> `cargo factory tx gc`. Protected guardrail changes require `Guardrail-Change: <reason>` or `allow-guardrail-change` label.
- Keep `.env.example` / `AppConfig` synced (`cargo factory env-sync`), regenerate OpenAPI/TS contracts (`make contracts`), and keep `Rust 1.100.1` pins aligned.
- Follow `docs/ENGINEERING_GUIDELINES.md` and update docs in the same commit (`./scripts/check-docs-freshness.sh`).
- Use `bd` (Beads), `cargo factory graph`, and `codegraph`; validate with `./scripts/check-all.sh` and `cargo factory verify --json` (Verifier v4).
