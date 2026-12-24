# CLAUDE.md — Claude Code Instructions

Follow [AGENTS.md](AGENTS.md) as the canonical rule set for this repository.

## Quick Commands (Container-First)
- `make check` — run architecture, docs (incl. Mermaid + link checks), lifecycle, fmt, clippy, tests, and OSS license checks
- `make env-sync` / `make contracts` — non-destructively sync `.env` and regenerate OpenAPI 3.1 + TS types
- `make up` / `make up-obs` / `make up-llm` / `make down` — start lean stack, add observability profile, add local LLM profile, or stop
- `make backup` / `make restore ARCHIVE=<path>` — 1-click PostgreSQL + `blobs_data` snapshot/restore
- `make codegraph-init` / `make codegraph-status` — refresh/inspect CodeGraph AST index
- `make beads-ready` / `make beads-prime` — inspect Beads (`bd`) tasks and workflow context

## Reminders
- Bootstrap context with `cargo factory context --task "<goal>" --budget 4000`, `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Query CodeGraph before adding any code to prevent redundancy.
- Use `app-pools` for all DB/Redis/HTTP/NATS/async/write/log pooling and reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, and `app-resilience`.
- Use `app_http::observe_router` and `app_http::shutdown_signal` in every HTTP microservice.
- Enforce structured Markdown, Mermaid diagrams, and **same-commit documentation freshness** (`./scripts/check-docs-freshness.sh --staged` via `make install-hooks`) plus [docs/ENGINEERING_GUIDELINES.md](docs/ENGINEERING_GUIDELINES.md).
- Track all work and decisions in Beads using [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md) and follow [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).
