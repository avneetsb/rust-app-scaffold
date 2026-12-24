# Antigravity Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Bootstrap context via `cargo factory context --task "<goal>" --budget 4000`, `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Follow the full 18-stage agentic development lifecycle in `docs/lifecycle/AGENTIC_LIFECYCLE.md`.
- Use CodeGraph before implementing to eliminate redundancy; track tasks and decisions in Beads (`bd`) with atomic (< 5 min) leaf tasks.
- Enforce pure-OSS, containerized, zero-host-dependency execution, `crates/app-pools`, `app-auth` (on `/api/*`), `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- Keep `.env.example` / `AppConfig` / OpenAPI contracts synced (`make env-sync`, `make contracts`), use `--profile obs` / `--profile llm` for optional stacks, and enforce structured Markdown + Mermaid diagrams (`./scripts/check-docs.sh`).
- Verify formatting, Clippy (`-D warnings`), tests, architecture, docs, lifecycle, and `cargo factory verify --json` before closing work.
