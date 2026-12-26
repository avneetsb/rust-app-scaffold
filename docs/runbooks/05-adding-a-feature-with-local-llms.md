# 05 — Adding a Feature with Local or Low-Cost LLMs

Ship full-stack features reliably using `qwen3:30b-a3b` locally (`--profile llm`) or low-cost cloud models (Claude Haiku, Gemini Hydrogen, ChatGPT Luna) without fighting context overflow or drift.

## 1. Choose Your Spec Path

- **Zero-CLI (recommended for non-technical builders):** Open **Factory Studio** (`make up-studio`) → **Visual Field Builder** (or Plain-English AI Spec Drafter), inspect the `CREATE`/`PATCH` file preview, and click **Apply**.
- **Declarative YAML:** Copy an example from `specs/examples/`, validate, and compile deterministically:
  ```bash
  cargo factory validate-spec --all
  cargo factory generate --spec specs/my-feature.yaml --apply
  ```

## 2. Start an Optional Local LLM (Zero API Cost)

```bash
make up-llm
docker compose -f compose.yaml -f compose.llm.yaml exec ollama ollama pull qwen3:30b-a3b
```

## 3. Implement Only Narrow `FACTORY_FILL` Logic in an Isolated Worktree

```bash
# 1. Start isolated worktree transaction from latest origin/main
cargo factory tx begin my-feature --from-origin

# 2. Run autonomous repair loop (AST Context v4 + policy-proxy + Verifier v4 + 2-strike escalation)
./scripts/agent-loop.sh \
  --task "Implement validation logic for my-feature" \
  --focus my-feature \
  --agent-cmd "./scripts/llm-harness.sh" \
  --open-pr
```

Or connect any MCP-capable harness (Claude Code, Pi, OpenHands, Cursor) via `./scripts/mcp-stdio.sh` (`.mcp.json`) exposing all **20 Software Factory MCP v2 tools** + `resources/*` + `prompts/*`.

## 4. Check Blast Radius & Refresh Contracts

```bash
cargo factory graph --symbol MyHandler
make contracts          # Export OpenAPI 3.1 + regenerate ui/src/generated/*.d.ts
make verify             # Verifier v4 (12 checks + repair hints)
```

## 5. Benchmark Models Empirically

```bash
./evals/run-eval.sh --tier trap "true"   # Sanity check: must score 0/6 (noop_no_changes)
./evals/run-eval.sh --all "./scripts/llm-harness.sh" --report eval-report.json
```

See also [Software Factory](../factory/SOFTWARE_FACTORY.md), [Cognitive Engine](../COGNITIVE_ENGINE.md), and [Spec Compiler](../SPEC_COMPILER.md).
