# Pi Agent Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Run all commands container-first via `make` / `docker compose -f compose.yaml -f compose.tools.yaml --profile tools`.
- Enforce the 18-stage lifecycle documented in `docs/lifecycle/AGENTIC_LIFECYCLE.md`.
- Enforce recursive atomic Beads decomposition (< 5 min leaf tasks, full mandatory fields).
- Query CodeGraph before writing code; never duplicate helpers across `services/*`.
- Close no task until `./scripts/check-all.sh` passes and edge cases/logging/errors/perf are reviewed.
