# Software Factory & 18-Stage Lifecycle

This repository operates as a **Solo Autonomous Software Factory** supporting Pi, Codex, Claude Code, Antigravity, GitHub Copilot, DeepSeek Harness, and OpenHands.

## Autonomous Loop

```mermaid
flowchart LR
  Idea["Plain-English Goal"] --> Tier{"Risk Tier"}
  Tier --> Ctx["cargo factory context --budget 4000"]
  Ctx --> Cards[".agent/cards/*.md + PITFALLS_LEDGER"]
  Cards --> Build["Build (crates/* -> services/*)"]
  Build --> Hook[".githooks/pre-commit (docs freshness + secret guard)"]
  Hook --> Verify["cargo factory verify --json"]
  Verify --> Contracts["make contracts & make env-sync"]
```

## Key Tools

- **`cargo factory` (`crates/xtask`):** `context` (AST v2), `tx`, `mcp`, `env-sync`, `openapi-export`, `codegen-ts`, `validate-spec`, `generate`, `scaffold-service`, `scaffold-adapter`, `scaffold-ui-page`, `scaffold-job`, `scaffold-entity`, `snapshot`, `undo`, `verify` (`--repair-hints`), `doctor`.
- **2-Strike Autonomous Loop & Evals v2:** `scripts/agent-loop.sh` + 15-task `evals/tasks.json` (incl. 4 pitfall traps) + compile-tested `docs/exemplars/`.
- **CodeGraph:** Query AST impact before editing (`make codegraph-init` / `make codegraph-status`).
- **Beads (`bd`):** Recursive atomic task breakdown (< 5 min leaf tasks) with all required fields (`make beads-ready`).
- **Pre-Commit Documentation Rule:** `.githooks/pre-commit` runs `scripts/check-docs-freshness.sh --staged` so every code/config/infra commit also keeps documentation, indexes, and Mermaid diagrams accurate.
- **Harness Configs:** `.harnesses/{pi,deepseek,openhands}/` + optional local Ollama (`make up-llm`).
