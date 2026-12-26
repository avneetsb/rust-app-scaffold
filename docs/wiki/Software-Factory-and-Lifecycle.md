# Software Factory & Lifecycle

Designed so non-technical solo operators and low-cost/local coding agents (Pi, Codex, Claude Code, Antigravity, Copilot, DeepSeek Harness, OpenHands) can build reliable enterprise-grade Rust software safely.

## Software Factory v4 Loop

```mermaid
flowchart LR
  Task["Task / Plain-English Goal"] --> Ctx["AST Context v4 (cargo factory context)"]
  Ctx --> Draft["Visual Field Builder / AI Spec Drafter"]
  Draft --> TX["Isolated Worktree (tx begin --from-origin)"]
  TX --> Agent["Agent + 20-Tool MCP v2 Server"]
  Agent --> Loop["agent-loop.sh v3 (auto-revert + autofix + llm-harness)"]
  Loop --> Ver["Verifier v4 (12 checks + Clippy JSON + cargo-deny)"]
  Ver -- "2x same fingerprint" --> Esc["Escalate to Fallback Agent"]
  Esc --> Ver
  Ver -- "all_ok: true" --> PR["cargo factory tx pr --auto-merge"]
```

## Core Components

- **AST Context v4 (`crates/xtask/src/context.rs`) & `cargo factory graph`:** Strips function bodies via `syn`, supports 2-char domain terms, stemming, multi-card injection, `--focus ui`, `services/*` `pub(crate)`/route signatures, generics/enum payloads, and pure-Rust blast-radius impact queries.
- **Verifier v4 (`crates/xtask/src/verify.rs`):** 12 checks (`arch`, `docs`, `docs_fresh`, `lifecycle`, `env_sync`, `syn` AST `migrations`, `fmt`, Clippy JSON, `test`, `benches`, `deny`, read-only `openapi_drift`) with error-code-preserving FNV-1a fingerprinting and targeted repair hints.
- **20-Tool Stdio MCP v2 Server (`./scripts/mcp-stdio.sh`):** Exposes all 20 `factory_*` tools plus `resources/*` and `prompts/*`, dynamic `protocolVersion`, path traversal jail, `tx` worktree scoping, and locked-down `factory_tx_pr`.
- **Hardened `scripts/agent-loop.sh` v3 (`--sandbox`) & `llm-harness.sh`:** Runs agents inside an optional zero-trust container (`--network none`, `--cap-drop ALL`, `--read-only`, `.env` masked), works with Ollama/OpenAI-compatible/Anthropic endpoints, auto-reverts protected edits, runs deterministic auto-fixers, escalates on 2-strike fingerprints, and opens PRs safely.
- **Spec Compiler v2, 22 Behavioral Evals & Multi-Model Leaderboard:** `specs/schema.json` + `FACTORY_ANCHOR` + `FACTORY_FILL` code generation (now with `references` foreign keys, KPI summary cards, and formula-safe CSV export), `docs/exemplars/*.md` compile-tested examples, `evals/tasks.json` (22 behavioral tasks), and `evals/benchmark-models.sh` (`make benchmark-models`).
- **18-Stage Lifecycle & Beads:** `intake → prd/rfc → ... → validate → close` enforced by `scripts/check-lifecycle.sh`, CodeGraph/Graph impact checks, and atomic `< 5 min` Beads tasks.
