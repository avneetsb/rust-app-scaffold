# CLAUDE.md — Claude Code Instructions

Follow [AGENTS.md](AGENTS.md) as the canonical rule set for this repository.

## Quick Commands (Container-First)
- `make check` — run architecture, docs, lifecycle, fmt, clippy, tests, and OSS license checks
- `make codegraph-init` / `make codegraph-status` — refresh/inspect CodeGraph AST index
- `make beads-ready` / `make beads-prime` — inspect Beads (`bd`) tasks and workflow context
- `make up` / `make down` — start/stop the full isolated Docker stack

## Reminders
- Query CodeGraph before adding any code to prevent redundancy.
- Use `app-pools` for all DB/Redis/HTTP/NATS/async/write/log pooling.
- Track all work and decisions in Beads using [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md).
- Follow the 18-stage lifecycle in [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).
