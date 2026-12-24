# Codex CLI Instructions

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Start with `cargo factory context --task "<goal>" --budget 4000`, `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Respect crates-first DAG: `crates/*` -> `services/*`; never cross-import services.
- Never bypass `crates/app-pools` for DB, Redis, HTTP, NATS, async concurrency, batched writes, or logging; reuse `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, and `app_http::shutdown_signal`.
- Prefer extending existing helpers over creating new abstractions (DRY / KISS / YAGNI / SOLID).
- Keep `.env.example` / `AppConfig` synced (`cargo factory env-sync`), regenerate OpenAPI/TS contracts (`make contracts`), and use `--profile obs` / `--profile llm` for optional stacks.
- Follow `docs/ENGINEERING_GUIDELINES.md` and update docs in the same commit as code/config/infra changes (enforced by `./scripts/check-docs-freshness.sh` and `.githooks/pre-commit`).
- Use `bd` (Beads) for issue/decision tracking and `codegraph` for pre-edit discovery and impact analysis; validate with `./scripts/check-all.sh` and `cargo factory verify --json`.
