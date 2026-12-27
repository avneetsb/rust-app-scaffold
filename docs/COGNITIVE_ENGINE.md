# Small-Model Cognitive Engine

The **Small-Model Cognitive Engine** (`crates/xtask`: `context.rs`, `graph.rs`, `patch.rs`, `verify.rs`, `migrations_lint.rs`, `tx.rs`, `mcp.rs`, plus `scripts/agent-loop.sh`, `scripts/llm-harness.sh`, `docs/exemplars/`, `.harnesses/`, and `evals/`) minimizes context waste, prevents drift, and recovers deterministically when running local MoE models (`Qwen4 35B-A3B`, `Qwen3 30B-A3B`) or low-cost cloud models (`Haiku`, `Hydrogen`, `Luna`) on barebones harnesses.

## Cognitive Execution Loop

```mermaid
flowchart TB
  Goal["Task / Bead ID"] --> Tx["cargo factory tx begin &lt;slug&gt; (Isolated Worktree)"]
  Tx --> Ctx["AST Context v4 (syn + 1-hop Traits + Micro-Card + Exemplar + Ranked Pitfalls)"]
  Ctx --> Primary["Primary Agent (Local / Low-Cost Model)"]
  Primary --> Patch["cargo factory patch / factory_patch (Atomic Search-Replace)"]
  Patch --> Policy["./scripts/policy-proxy.sh --base origin/main"]
  Policy --> Verify["cargo factory verify --json --repair-hints"]
  Verify -- "all_ok == true" --> PR["cargo factory tx pr &lt;slug&gt; (Full Check + PR)"]
  Verify -- "fail (fingerprint)" --> Strike{"2 Identical Fingerprints?"}
  Strike -- "No" --> Primary
  Strike -- "Yes" --> Fallback["Escalate to --fallback Agent"]
  Fallback --> Policy
  PR --> Done["Clean Branch &amp; Verified Build"]
  MCP["Stdio MCP v3 Server (cargo factory mcp)"] -. "21 Tools" .-> Primary
  MCP -. "21 Tools" .-> Fallback
```

## Components

| Component | File | Purpose |
|-----------|------|---------|
| **AST Context v4** | `crates/xtask/src/context.rs` | `syn`-parsed public signatures (bodies stripped), 1-hop `app-*` trait deps (inline-table safe), card/exemplar routing, keyword-ranked pitfalls, strict token cap |
| **Workspace Graph** | `crates/xtask/src/graph.rs` | Pure-Rust crate/service dependency & Rust + TS/TSX symbol impact analyzer (`truncated` flag) |
| **Atomic Patcher** | `crates/xtask/src/patch.rs` | Forgiving exact / unique whitespace-trimmed search-replace patcher with path jailing and secret/guardrail blocks (`cargo factory patch`) |
| **Repair-Hint Verifier v4** | `crates/xtask/src/verify.rs` | Compact JSON verification with error-code-preserving FNV-1a `error_fingerprint`, micro-recipe `repair_hints` (`E0308`/`E0599`/`E0425`/`no_raw_env_var`), and explicit `cargo-deny` skip notice |
| **Worktree Transactions** | `crates/xtask/src/tx.rs` | Atomic `.factory-tx/<slug>` worktrees (`begin`, `status`, `pr`, `sync`, `gc`, `abort`) with full verify + 0-commit PR guard |
| **Built-In MCP v3 Server** | `crates/xtask/src/mcp.rs` | Zero-dependency JSON-RPC 2.0 stdio server (`2025-06-18` default) exposing **21 tools**, in-process `env_sync`/`snapshot`, 300s subprocess timeouts, and `resources/*` + `prompts/*` |
| **2-Strike Agent Loop (v3 + `--sandbox`)** | `scripts/agent-loop.sh` | Runs primary agent (optionally inside a zero-trust worktree-safe container with `.git` mount, scratch `$HOME`, shared `target/`, and VirtioFS-safe `.env` mask), reverts committed/uncommitted protected & secret edits, auto-fixes fmt/env-sync, escalates to `--fallback` after 2 identical fingerprints |
| **Multi-Provider Harness** | `scripts/llm-harness.sh` | Zero-dependency runner mapping `LLM_PROVIDER` (`ollama`, `openai`, `openai_compatible`, `deepseek`, `openrouter`, `gemini`) to endpoints/keys while allowing `.env.example` |
| **Multi-Model Benchmark Runner** | `evals/benchmark-models.sh` | Runs `evals/run-eval.sh` across a `<provider>:<model>` matrix (`make benchmark-models`) and writes JSON + Markdown leaderboard reports |
| **Golden Exemplars** | `docs/exemplars/*.md` + `crates/app-testkit/tests/exemplars.rs` | Compile-tested reference patterns guaranteed to match live workspace traits |
| **Behavioral Evals** | `evals/tasks.json` + `evals/run-eval.sh` | 22 isolated-worktree tasks (`fast`, `standard`, `trap`) incl. explicit pitfall traps |

## Quick Commands

```bash
# Token-budgeted AST context JSON
cargo factory context --task "Add expense endpoint" --focus app-db --budget 3000 --json

# Atomic search-replace edit (safe for 30B local models)
cargo factory patch --file crates/app-core/src/lib.rs --find "old" --replace "new" --dry-run

# Full verifier with actionable micro-recipe repair hints
cargo factory verify --json --repair-hints

# Atomic worktree transaction & PR
cargo factory tx begin my-feature --from-origin
cargo factory tx status
cargo factory tx pr my-feature --title "feat(core): add my-feature"

# Run 2-strike loop inside worktree-safe zero-trust container sandbox
./scripts/agent-loop.sh --task "Add helper" --focus app-core --tx my-feature --sandbox \
  --primary "LLM_PROVIDER=ollama LLM_MODEL=qwen3:30b-a3b ./scripts/llm-harness.sh" \
  --fallback "LLM_PROVIDER=openai LLM_MODEL=gpt-4o-mini ./scripts/llm-harness.sh" --auto-abort

# Benchmark multiple local/cloud models empirically
./evals/benchmark-models.sh --models "ollama:qwen3:30b-a3b,deepseek:deepseek-chat" --tier trap
```
