# Pi Agent Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Bootstrap with `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST v4), `cargo factory graph`, 20-tool MCP v2 (`./scripts/mcp-stdio.sh`), `.agent/cards/*.md`, and `docs/context/PITFALLS_LEDGER.md`.
- Run all commands container-first via `make` / `compose.tools.yaml` (`--profile obs`, `--profile llm`, `--profile studio`, or zero-compile `make up-ghcr`).
- Reuse `app-pools`, `app-auth`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-llm`, `app-io`, `app-audit`, `app-webhooks`, `app_http::observe_router`, and `app_http::shutdown_signal`.
- `main` is strictly PR-only (zero bypass, squash-only). Isolate edits with `cargo factory tx begin <slug> --from-origin` -> `cargo factory tx pr` -> `cargo factory tx gc`. Protected guardrail edits require `Guardrail-Change: <reason>` or `allow-guardrail-change`.
- Keep `.env.example` / `AppConfig` / OpenAPI contracts synced (`make env-sync`, `make contracts`), follow `docs/ENGINEERING_GUIDELINES.md`, and update docs in the same commit (`./scripts/check-docs-freshness.sh --staged`).
- Query `cargo factory graph` / CodeGraph before writing code; close no task until `./scripts/check-all.sh` and `cargo factory verify --json` (Verifier v4) pass.
