# Small-Model Cognitive Engine

The **Small-Model Cognitive Engine** (`crates/xtask`: `context.rs`, `verify.rs`, `tx.rs`, `mcp.rs`, plus `scripts/agent-loop.sh`, `docs/exemplars/`, `.harnesses/`, and `evals/`) minimizes context waste, prevents drift, and recovers deterministically when running local MoE models (`Qwen4 35B-A3B`) or low-cost cloud models (`Haiku`, `Hydrogen`, `Luna`) on barebones harnesses.

## Cognitive Execution Loop

```mermaid
flowchart TB
  Goal["Task / Bead ID"] --> Tx["cargo factory tx begin &lt;slug&gt; (Isolated Worktree)"]
  Tx --> Ctx["AST Context v2 (syn + 1-hop Traits + Micro-Card + Exemplar + Ranked Pitfalls)"]
  Ctx --> Primary["Primary Agent (Local / Low-Cost Model)"]
  Primary --> Policy["./scripts/policy-proxy.sh"]
  Policy --> Verify["cargo factory verify --fast --json --repair-hints"]
  Verify -- "all_ok == true" --> Commit["cargo factory tx commit &lt;slug&gt; (Merge --no-ff)"]
  Verify -- "fail (fingerprint)" --> Strike{"2 Identical Fingerprints?"}
  Strike -- "No" --> Primary
  Strike -- "Yes" --> Fallback["Escalate to --fallback Agent"]
  Fallback --> Policy
  Commit --> Done["Clean Branch &amp; Verified Build"]
  MCP["Stdio MCP Server (cargo factory mcp)"] -. "7 Tools" .-> Primary
  MCP -. "7 Tools" .-> Fallback
```

## Components

| Component | File | Purpose |
|-----------|------|---------|
| **AST Context v2** | `crates/xtask/src/context.rs` | `syn`-parsed public signatures (bodies stripped), 1-hop `app-*` trait deps, card/exemplar routing, keyword-ranked pitfalls, strict token cap |
| **Repair-Hint Verifier** | `crates/xtask/src/verify.rs` | Compact JSON verification with line-number-agnostic FNV-1a `error_fingerprint` and deduplicated `repair_hints` |
| **Worktree Transactions** | `crates/xtask/src/tx.rs` | Atomic `.factory-tx/<slug>` worktrees (`begin`, `status`, `commit`, `abort`) |
| **Built-In MCP Server** | `crates/xtask/src/mcp.rs` | Zero-dependency JSON-RPC 2.0 stdio server exposing 7 factory tools |
| **2-Strike Agent Loop (v3 + `--sandbox`)** | `scripts/agent-loop.sh` | Runs primary agent (optionally inside a zero-trust `--network none`, `--cap-drop ALL`, `--read-only` container masking `.env`), reverts protected edits, auto-fixes fmt/env-sync, escalates to `--fallback` after 2 identical fingerprints, optional `--open-pr` / `--auto-abort` |
| **Multi-Model Benchmark Runner** | `evals/benchmark-models.sh` | Runs `evals/run-eval.sh` across a comma-separated `<provider>:<model>` matrix (`make benchmark-models`) and writes JSON + Markdown leaderboard reports |
| **Golden Exemplars** | `docs/exemplars/*.md` + `crates/app-testkit/tests/exemplars.rs` | Compile-tested reference patterns guaranteed to match live workspace traits |
| **Evals v2** | `evals/tasks.json` + `evals/run-eval.sh` | 15 isolated-worktree tasks incl. 4 explicit pitfall traps (`--all`, `--tier`, `--report`) |

## MCP Tools (`cargo factory mcp`)

1. `factory_context` — AST v2 token-budgeted bundle (`task`, `focus?`, `budget?`)
2. `factory_verify` — compact checks + `error_fingerprint` + `repair_hints` (`fast?`, `max_errors?`)
3. `factory_validate_spec` — validate `specs/*.yaml` (`spec?`, `all?`)
4. `factory_generate` — compile `FeatureSpec` (dry-run unless `apply=true`)
5. `factory_doctor` — workspace health summary
6. `factory_pitfall_record` — append a solved error to `PITFALLS_LEDGER.md`
7. `factory_tx_status` — list open `.factory-tx/` worktrees

## Quick Commands

```bash
# Token-budgeted AST context JSON
cargo factory context --task "Add expense endpoint" --focus app-db --budget 3000 --json

# Fast verifier with actionable repair hints
cargo factory verify --fast --json --repair-hints

# Atomic worktree transaction
cargo factory tx begin my-feature
cargo factory tx status
cargo factory tx commit my-feature -m "feat: add my-feature"

# Run 2-strike loop inside zero-trust container sandbox (--network none, .env masked)
./scripts/agent-loop.sh --task "Add helper" --focus app-core --tx my-feature --sandbox \
  --primary "./scripts/llm-harness.sh" \
  --fallback "cloud-agent --prompt-file \$PROMPT_FILE" --auto-abort

# Benchmark multiple local/cloud models empirically
./evals/benchmark-models.sh --models "ollama:qwen3:30b-a3b,anthropic:claude-haiku-4-5" --tier trap
```
