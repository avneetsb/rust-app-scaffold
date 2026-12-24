# Personal Multi-Model Eval Suite (`evals/`)

Benchmark small/local models (`Qwen4 35B-A3B`, `Qwen3-30B-A3B`, etc.) and low-cost cloud models
(`Claude Haiku`, `Gemini Hydrogen`, `ChatGPT Luna`) across barebones harnesses (`Pi`, `DeepSeek`, `OpenHands`)
against this exact repository.

## Running an Eval Task
```bash
./evals/run-eval.sh <task-id> "<harness-command-using-$PROMPT_FILE>"
```
Each task runs in an isolated temporary `git worktree`, injects a <4k-token `cargo factory context` pack,
and scores pass/fail via `./scripts/policy-proxy.sh && cargo factory verify --json`.
