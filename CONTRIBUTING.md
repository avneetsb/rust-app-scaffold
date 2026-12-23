# Contributing

Thank you for contributing to this pure-Rust, 100% free open-source platform.

## Before You Start
1. Read [AGENTS.md](AGENTS.md) and [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).
2. Create or claim an atomic task in Beads (`bd`) using [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md).
3. Query CodeGraph before implementing to avoid duplicating existing helpers or crates.

## Rules
- Keep shared logic inside `crates/*` (libraries and helpers first).
- Route all DB, Redis, HTTP, NATS, log, async, and write pools through `crates/app-pools`.
- Govern schema changes with `crates/app-migrations` and `crates/app-db`.
- Keep all dependencies free open-source (`cargo deny check licenses`).
- Run `make check` (`./scripts/check-all.sh`) before opening a PR.
- Use Conventional Commits (see [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md)).
