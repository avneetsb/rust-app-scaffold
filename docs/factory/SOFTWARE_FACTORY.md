# Software Factory Guide (Solo Autonomous Operator)

This repository operates as a **Solo Autonomous Software Factory**: a single non-technical builder describes an outcome in plain English, and local or low-cost coding agents (Pi, Codex, Claude Code, Antigravity, GitHub Copilot, DeepSeek Harness, OpenHands) deliver tested, authenticated, observable, durable, well-documented software while preserving full current and historical context.

## Autonomous Delivery Loop

```mermaid
flowchart LR
  Idea["Plain-English Request"] --> Tier{"Risk Tier Classifier"}
  Tier -- "Tier 1: Fast" --> Ctx["cargo factory context (--budget 4000)"]
  Tier -- "Tier 2: Standard" --> Ctx
  Tier -- "Tier 3: Architectural" --> Spec["RFC + SPEC + ADR"]
  Spec --> Ctx
  Ctx --> Cards["Read .agent/cards/*.md + PITFALLS_LEDGER"]
  Cards --> Build["Scaffold / Edit (crates/* -> services/*)"]
  Build --> Policy["./scripts/policy-proxy.sh --base origin/main"]
  Policy --> Verify["cargo factory verify --json"]
  Verify -- "fail" --> Fix["Repair Using Structured Diagnostics"]
  Fix --> Policy
  Verify -- "pass" --> Contracts["make contracts & make env-sync"]
  Contracts --> Ship["Backup / Deploy / Notify Owner"]
```

## Risk-Tiered Fast Tracks (All 18 Stages, Zero Unnecessary Gates)

| Tier | Example Change | Required Stages (Lightweight vs Full) |
|------|----------------|----------------------------------------|
| **Tier 1 — Fast Track** | Typo, copy tweak, small bugfix, config tune | `intake -> research (CodeGraph) -> build -> test -> verify -> close` |
| **Tier 2 — Standard Feature** | New API endpoint, UI screen, background job | Full 18 stages using lightweight inline Bead notes; contracts regenerated via `make contracts` |
| **Tier 3 — Architectural** | New microservice, DB engine change, auth/security model | Full 18 stages with written RFC, SPEC, ADR, prototype spike, benchmark, and explicit review |

## Keeping Context Fresh Without Token Bloat

Every agent starts a session by reading compact, high-signal artifacts:
1. [AGENTS.md](../../AGENTS.md) — non-negotiable rules.
2. [PROJECT_CONTEXT.md](../context/PROJECT_CONTEXT.md) — live map of crates, services, DB, routes, and metrics.
3. [DECISION_LEDGER.md](../context/DECISION_LEDGER.md) — compact history of *why* decisions were made.
4. [PITFALLS_LEDGER.md](../context/PITFALLS_LEDGER.md) — previously solved bugs so agents never repeat them.
5. Task recipes in `.agent/cards/*.md` (`add-endpoint`, `add-entity`, `add-job`, `add-ui-component`, `fix-clippy`, `safe-migration`).

## Factory CLI (`crates/xtask`)

| Command | Description |
|---------|-------------|
| `cargo factory context --task "<goal>" --focus <c\|ui> --budget 4000 [--json]` | Emit AST v4 token-budgeted context (multi-cards, generics, service routes, UI TS sigs) |
| `cargo factory graph [--symbol <s> \| --crate <p>] [--json]` | Pure-Rust workspace dependency & symbol blast-radius analyzer |
| `cargo factory tx <begin\|status\|commit\|pr\|sync\|gc\|abort>` | Container-portable atomic Git worktree transaction lifecycle |
| `cargo factory mcp` (`./scripts/mcp-stdio.sh`) | Zero-dependency stdio MCP v2 server (20 tools + resources + prompts + path jail) |
| `cargo factory env-sync [--check] [--require-env]` | Non-destructively sync `.env` from `.env.example` |
| `cargo factory openapi-export` | Dump OpenAPI 3.1 JSON snapshots into `contracts/openapi/` |
| `cargo factory codegen-ts` | Generate TypeScript types in `ui/src/generated/*.d.ts` (pinned `openapi-typescript`) |
| `cargo factory validate-spec --all --json` | Validate declarative `FeatureSpec` files (incl. SQL-default & keyword guards) |
| `cargo factory generate --spec <yaml> [--apply]` | Compile full-stack vertical slice (migration, DB, API, scheduled job, UI) idempotently |
| `cargo factory scaffold-service --name <k> --port <p> --route <r> [--apply]` | Scaffold auth-protected, observable microservice wired into Compose/Caddy/Prometheus |
| `cargo factory scaffold-adapter --port <p> --name <n> [--apply]` | Scaffold hexagonal adapter stub implementing a crate port trait |
| `cargo factory scaffold-ui-page --name <n> --title <t> [--apply]` | Scaffold standalone `shadcn/ui` tab wired into `ui/src/App.tsx` |
| `cargo factory scaffold-job <name>` | Scaffold a hexagonal `JobHandler` |
| `cargo factory scaffold-entity <name> [--full-stack]` | Scaffold SeaORM migration (or full vertical slice) |
| `cargo factory verify [--fast] [--json] [--repair-hints]` | Verifier v4 (Clippy JSON, read-only OpenAPI drift, `cargo-deny`, AST migrations) |
| `cargo factory doctor` | Check Docker, containers, `.env` drift, migrations, and contracts |

## Harness Profiles & Local LLM Mode

Ready-to-use harness configs live in `.mcp.json`, `.openhands/microagents/repo.md`, `.cursor/rules/factory.mdc`, `.claude/settings.json`, and `.harnesses/{pi,deepseek,openhands}/`. Use `./scripts/llm-harness.sh` with `./scripts/agent-loop.sh` (v3) against local Ollama (`make up-llm`, `compose.llm.yaml`, `--profile llm`) or any OpenAI-compatible API, and run `./evals/run-eval.sh` for real behavioral assertions.
