# Codex CLI Instructions

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Respect crates-first DAG: `crates/*` -> `services/*`; never cross-import services.
- Never bypass `crates/app-pools` for DB, Redis, HTTP, NATS, async concurrency, batched writes, or logging.
- Prefer extending existing helpers over creating new abstractions (DRY / KISS / YAGNI / SOLID).
- Use `bd` (Beads) for issue/decision tracking and `codegraph` for pre-edit discovery and impact analysis.
- Validate with `./scripts/check-all.sh` (or `make check`).
