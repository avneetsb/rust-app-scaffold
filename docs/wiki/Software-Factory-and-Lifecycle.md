# Software Factory & Lifecycle

Designed so non-technical solo operators and low-cost/local coding agents (Pi, Codex, Claude Code, Antigravity, Copilot, DeepSeek Harness, OpenHands) can build reliable enterprise-grade Rust software safely.

## Software Factory v5 Loop

```mermaid
flowchart LR
  Task["Task / Plain-English Goal"] --> Ctx["AST Context v4 (cargo factory context)"]
  Ctx --> Draft["Visual Field Builder / AI Spec Drafter"]
  Draft --> TX["Isolated Worktree (tx begin --from-origin)"]
  TX --> Agent["Agent + 22-Tool MCP v3 Server"]
  Agent --> Loop["agent-loop.sh --sandbox --tx"]
  Loop --> Ver["Verifier v4 (12 checks + Clippy JSON + cargo-deny)"]
  Ver -- "2x same fingerprint" --> Esc["Escalate to Fallback Agent"]
  Esc --> Ver
  Ver -- "all_ok: true" --> PR["cargo factory tx pr --auto-merge"]
```

## Core Components

- **AST Context v4 (`crates/xtask/src/context.rs`) & `cargo factory graph`:** Strips function bodies via `syn`, parses inline-table deps, scans TS/TSX, reports `truncated`, supports 2-char domain terms, stemming, multi-card injection, `--focus ui`, and pure-Rust blast-radius impact queries.
- **Verifier v4 (`crates/xtask/src/verify.rs`):** 12 checks (`arch`, `docs`, `docs_fresh`, `lifecycle`, `env_sync`, `syn` AST `migrations` w/ block-comment stripping & `up()` span lines, `fmt`, Clippy JSON, `test`, `benches`, `deny` w/ explicit skip notice, read-only `openapi_drift`) with targeted micro-recipe hints.
- **22-Tool Stdio MCP v3 Server (`./scripts/mcp-stdio.sh`):** Exposes all 22 `factory_*` tools (incl. `factory_patch` and `factory_uncompile`) plus `resources/*` and `prompts/*`, `2025-06-18` fallback, ancestor symlink checks, in-process `env_sync`/`snapshot`, and 300s subprocess timeouts.
- **Worktree-Safe `scripts/agent-loop.sh --sandbox --tx` & Multi-Provider `llm-harness.sh`:** Runs agents inside a hardened container (`.git` mount, shared `target/`, scratch `$HOME`, VirtioFS-safe empty `.env` mask), reverts committed guardrail/secret edits, and routes across `ollama`, `openai`, `openai_compatible`, `deepseek`, `openrouter`, and `gemini`.
- **Spec Compiler v3, 22 Behavioral Evals & Multi-Model Leaderboard:** `specs/schema.json` + `FACTORY_ANCHOR` + `FACTORY_FILL` code generation (`references` FKs, KPIs, CSV export, `api.notify_on_create`, `ui.icon` allowlist, safe `uncompile`), `evals/tasks.json` (22 behavioral tasks with failure logs + `git add -N` untracked checks), and `evals/benchmark-models.sh` (`fast, standard, trap`).
- **18-Stage Lifecycle & Beads:** `intake → prd/rfc → ... → validate → close` enforced by `scripts/check-lifecycle.sh`, CodeGraph/Graph impact checks, and atomic `< 5 min` Beads tasks.
