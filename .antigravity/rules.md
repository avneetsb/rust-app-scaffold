# Antigravity Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Bootstrap context via `cargo factory context --task "<goal>" --budget 4000` (AST v3), 14-tool MCP (`cargo factory mcp`), `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Follow the full 18-stage agentic development lifecycle in `docs/lifecycle/AGENTIC_LIFECYCLE.md`.
- Use CodeGraph before implementing to eliminate redundancy; track tasks and decisions in Beads (`bd`) with atomic (< 5 min) leaf tasks.
- Enforce pure-OSS, containerized (`Rust 1.100.1`), zero-host-dependency execution, `crates/app-pools`, `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-llm`, `app-io`, `app-audit`, `app-webhooks`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- `main` is strictly PR-only (zero bypass, squash-only). Work in isolated branches/worktrees (`cargo factory tx begin --from-origin` -> `tx pr` -> `tx gc`). Guardrail edits require `Guardrail-Change: <reason>` or `allow-guardrail-change`.
- Follow `docs/ENGINEERING_GUIDELINES.md` and update docs in the same commit (`./scripts/check-docs-freshness.sh`).
- Verify with `./scripts/check-all.sh` and `cargo factory verify --json` (11 checks) before opening/merging PRs.
