# Software Factory & Lifecycle

Designed so non-technical solo operators and low-cost/local coding agents (Pi, Codex, Claude Code, Antigravity, Copilot, DeepSeek Harness, OpenHands) can build reliable enterprise-grade Rust software safely.

## Software Factory v3 Loop

```mermaid
flowchart LR
  Task["Task / Plain-English Goal"] --> Ctx["AST Context v3 (cargo factory context)"]
  Ctx --> Draft["FeatureSpec / AI Spec Drafter"]
  Draft --> TX["Isolated Worktree (tx begin --from-origin)"]
  TX --> Agent["Agent + 14-Tool MCP Server"]
  Agent --> Loop["agent-loop.sh v2 (auto-revert + fmt/env-sync autofix)"]
  Loop --> Ver["Verifier v3 (11 checks + repair hints)"]
  Ver -- "2x same fingerprint" --> Esc["Escalate to Fallback Agent"]
  Esc --> Ver
  Ver -- "all_ok: true" --> PR["cargo factory tx pr --auto-merge"]
```

## Core Components

- **AST Context v3 (`crates/xtask/src/context.rs`):** Strips function bodies via `syn`, scans all `src/**/*.rs` of up to 5 keyword-ranked direct `app-*` dependencies, preserves the `DECISION_LEDGER.md` header + newest 12 rows, ranks `PITFALLS_LEDGER.md`, and routes `.agent/cards/*.md` (incl. `add-integration.md` and `worktree-pr.md`).
- **Verifier v3 (`crates/xtask/src/verify.rs`):** 11 checks (`arch`, `docs`, `docs_fresh`, `lifecycle`, `env_sync`, `migrations`, `fmt`, `clippy`, `test`, `benches`, `openapi_drift`) with deterministic FNV-1a fingerprinting and targeted repair hints (`DYN_COMPAT`, `TYPE_MISMATCH`, `MIGRATION_DESTRUCTIVE`, `OPENAPI_DRIFT`, `TOO_MANY_LINES`, `RUSTFMT`, `ENV_SYNC`, etc.).
- **14-Tool Stdio MCP Server (`cargo factory mcp`):** `factory_context`, `factory_verify`, `factory_validate_spec`, `factory_generate`, `factory_doctor`, `factory_pitfall_record`, `factory_tx_status`, `factory_check_migrations`, `factory_env_sync`, `factory_openapi_export`, `factory_policy_check`, `factory_tx_begin`, `factory_tx_pr`, `factory_tx_abort`.
- **Hardened `scripts/agent-loop.sh` v2:** Automatically reverts forbidden protected-file edits, runs zero-LLM `cargo fmt --all` / `cargo factory env-sync` auto-fixers, escalates on 2-strike identical fingerprints, and supports `--open-pr` / `--auto-merge`.
- **Declarative Compiler & 22-Task Eval Suite:** `specs/schema.json` + `FACTORY_ANCHOR` + `FACTORY_FILL` code generation, `docs/exemplars/*.md` compile-tested examples, and `evals/tasks.json` (22 tasks incl. pitfall traps).
- **18-Stage Lifecycle & Beads:** `intake → prd/rfc → ... → validate → close` enforced by `scripts/check-lifecycle.sh`, CodeGraph impact checks, and atomic `< 5 min` Beads tasks.
