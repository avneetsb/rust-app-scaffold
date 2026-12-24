# Contributing

Thank you for contributing to this pure-Rust, 100% free open-source platform.

## Before You Start

1. Read [AGENTS.md](AGENTS.md), [docs/context/PROJECT_CONTEXT.md](docs/context/PROJECT_CONTEXT.md), [docs/context/PITFALLS_LEDGER.md](docs/context/PITFALLS_LEDGER.md), and [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).
2. Create or claim an atomic task in Beads (`bd`) using [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md).
3. Query CodeGraph before implementing to avoid duplicating existing helpers or crates.

## Rules

- Keep shared logic inside `crates/*` (libraries and helpers first); reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, and `app-resilience`.
- Route all DB, Redis, HTTP, NATS, log, async, and write pools through `crates/app-pools`.
- Govern schema changes with `crates/app-migrations` and `crates/app-db`.
- Keep all dependencies free open-source (`cargo deny check licenses`).
- Keep `.env.example` synced with `AppConfig` and regenerate contracts via `make contracts` when HTTP routes change.
- Follow structured Markdown + Mermaid diagram standards enforced by `./scripts/check-docs.sh`.
- Run `make check` (`./scripts/check-all.sh`) and `cargo factory verify --json` before opening a PR.
- Use Conventional Commits (see [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md)).
