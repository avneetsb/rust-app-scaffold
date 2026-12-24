# Pi Agent Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Bootstrap with `cargo factory context --task "<goal>" --budget 4000`, `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Run all commands container-first via `make` / `docker compose -f compose.yaml -f compose.tools.yaml --profile tools` (`--profile obs` for monitoring, `--profile llm` for local Ollama).
- Reuse `app-pools`, `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- Enforce the 18-stage lifecycle (`docs/lifecycle/AGENTIC_LIFECYCLE.md`) and recursive atomic Beads decomposition (< 5 min leaf tasks).
- Keep `.env.example` / `AppConfig` / OpenAPI contracts synced (`make env-sync`, `make contracts`), follow `docs/ENGINEERING_GUIDELINES.md`, and always update docs in the same commit (`./scripts/check-docs-freshness.sh --staged`).
- Query CodeGraph before writing code; close no task until `./scripts/check-all.sh` and `cargo factory verify --json` pass.
