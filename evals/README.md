# Personal Multi-Model Eval Suite (v2)

Benchmarks local small/MoE models (`Qwen4 35B-A3B`) and low-cost cloud agents (`Haiku`, `Hydrogen`, `Luna`) across **15 realistic solo-factory tasks** inside isolated Git worktrees, including **4 explicit pitfall traps** (`tier: "trap"`).

## Usage

```bash
# Single task
./evals/run-eval.sh tier2-new-job "your-agent-cli --prompt-file \$PROMPT_FILE"

# All pitfall traps
./evals/run-eval.sh --tier trap "your-agent-cli --prompt-file \$PROMPT_FILE" --report /tmp/traps.json

# Full 15-task suite
./evals/run-eval.sh --all "your-agent-cli --prompt-file \$PROMPT_FILE" --report /tmp/eval-report.json
```

## Task Tiers

- `fast` (2 tasks) — small pure-Rust helper & safety checks
- `standard` (9 tasks) — Spec Compiler, jobs, resilience, storage, notify, auth, ML, adapters
- `trap` (4 tasks) — `.env.example` drift, unbounded cache TTL, SQL `format!` injection, UI raw `fetch()`

Outputs JSON with `passed`, `total`, `pass_at_1`, and per-task `duration_secs` and `error_fingerprint`.
