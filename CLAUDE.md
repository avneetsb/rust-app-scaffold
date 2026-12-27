# CLAUDE.md — Claude Code Instructions

Follow [AGENTS.md](AGENTS.md) as the canonical rule set for this repository.

## Quick Commands (Container-First)
- `make check` — run architecture, docs (incl. Mermaid + links), lifecycle, fmt, clippy, tests (**32 `arch-tests`**), `env-sync --check`, `check-migrations`, and OSS license checks
- `make verify` — run Verifier v4 (Clippy JSON, read-only `openapi_drift`, `cargo-deny`, AST `migrations`, repair hints)
- `make env-sync` / `make contracts` — non-destructively sync `.env` and regenerate OpenAPI 3.1 + TS DTOs
- `make up-ghcr` / `make up` / `make up-obs` / `make up-llm` / `make up-studio` — pull GHCR or start lean/obs/llm/studio stacks
- `make install-hooks` — install `.githooks/pre-commit` + `.githooks/pre-push` (blocks direct `main` commits/pushes)
- `cargo factory tx begin <slug> --from-origin` / `tx pr` / `tx sync` / `tx gc` — PR-native worktree workflow
- `make backup` / `make restore-drill` / `make deploy-solo` / `make doctor-prod` — encrypted backups (`--profile backup` Restic+rclone), tmpfs drill, zero-downtime deploy & prod readiness doctor
- `make mcp` — launch **22-tool** stdio MCP v3 server (`./scripts/mcp-stdio.sh`); `make graph` — pure-Rust impact graph; `make beads-ready` — Beads

## Reminders
- Bootstrap context with `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST v4), `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Query CodeGraph before adding any code to prevent redundancy.
- Use `app-pools` for all DB/Redis/HTTP/NATS/async/write/log pooling and reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-llm`, `app-io`, `app-audit`, and `app-webhooks`.
- Use `app_http::observe_router` and `app_http::shutdown_signal` in every HTTP microservice; keep `Rust 1.100.1` pins synced.
- `main` is strictly PR-only with zero bypass; guardrail edits require `allow-guardrail-change` label or owner `Guardrail-Change: <reason>`.
- Enforce structured Markdown, Mermaid diagrams, and **same-commit documentation freshness** (`./scripts/check-docs-freshness.sh --staged`).
