#!/usr/bin/env bash
set -euo pipefail

# Multi-Model Empirical Benchmark Runner: executes evals/run-eval.sh across a comma-separated
# matrix of <provider>:<model> entries and emits JSON + Markdown leaderboard reports.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

MODELS="ollama:qwen3:30b-a3b"
MODE="all"
TARGET=""
OUT_DIR="${ROOT_DIR}/.context/benchmarks"
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: ./evals/benchmark-models.sh [options]

Options:
  --models "<spec1,spec2,...>"  Comma-separated <provider>:<model> list (default: ollama:qwen3:30b-a3b)
  --tier <tier>                 Filter eval tasks by tier (e.g. trap, tier1, tier2)
  --task <id>                   Run a single eval task id
  --out <dir>                   Output directory for reports (default: .context/benchmarks)
  --dry-run                     Preview model matrix and output files without running models
  -h, --help                    Show this help
EOF
}

need_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "[BENCH ERROR] $1 requires a value" >&2
    usage >&2
    exit 1
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --models) need_arg "$1" $#; MODELS="$2"; shift 2 ;;
    --tier) need_arg "$1" $#; MODE="tier"; TARGET="$2"; shift 2 ;;
    --task) need_arg "$1" $#; MODE="single"; TARGET="$2"; shift 2 ;;
    --out) need_arg "$1" $#; OUT_DIR="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[BENCH ERROR] Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

IFS=',' read -r -a MODEL_LIST <<< "${MODELS}"
if [[ "${#MODEL_LIST[@]}" -eq 0 ]]; then
  echo "[BENCH ERROR] --models must specify at least one <provider>:<model> entry." >&2
  exit 1
fi

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] Mode: ${MODE}${TARGET:+ (${TARGET})}"
  echo "[DRY-RUN] Output dir: ${OUT_DIR}"
  for entry in "${MODEL_LIST[@]}"; do
    trimmed="$(printf '%s' "${entry}" | tr -d '[:space:]')"
    [[ -z "${trimmed}" ]] && continue
    provider="${trimmed%%:*}"
    model="${trimmed#*:}"
    if [[ "${provider}" == "${trimmed}" || -z "${provider}" || -z "${model}" ]]; then
      echo "[BENCH ERROR] Invalid model spec '${trimmed}' (expected <provider>:<model>)" >&2
      exit 1
    fi
    slug="$(printf '%s_%s' "${provider}" "${model}" | tr -cs 'a-zA-Z0-9._-' '_' | sed 's/_$//')"
    echo "[DRY-RUN]   - provider=${provider} model=${model} -> ${OUT_DIR}/${slug}.json"
  done
  exit 0
fi

mkdir -p "${OUT_DIR}"
REPORT_PATHS=()

for entry in "${MODEL_LIST[@]}"; do
  trimmed="$(printf '%s' "${entry}" | tr -d '[:space:]')"
  [[ -z "${trimmed}" ]] && continue
  provider="${trimmed%%:*}"
  model="${trimmed#*:}"
  if [[ "${provider}" == "${trimmed}" || -z "${provider}" || -z "${model}" ]]; then
    echo "[BENCH ERROR] Invalid model spec '${trimmed}' (expected <provider>:<model>)" >&2
    exit 1
  fi
  slug="$(printf '%s_%s' "${provider}" "${model}" | tr -cs 'a-zA-Z0-9._-' '_' | sed 's/_$//')"
  out_json="${OUT_DIR}/${slug}.json"

  EVAL_ARGS=()
  case "${MODE}" in
    all) EVAL_ARGS=(--all "./scripts/llm-harness.sh") ;;
    tier) EVAL_ARGS=(--tier "${TARGET}" "./scripts/llm-harness.sh") ;;
    single) EVAL_ARGS=("${TARGET}" "./scripts/llm-harness.sh") ;;
  esac
  EVAL_ARGS+=(--report "${out_json}")

  echo "[BENCH] Running ${provider}:${model} (${MODE}${TARGET:+=${TARGET}})..."
  LLM_PROVIDER="${provider}" LLM_MODEL="${model}" ./evals/run-eval.sh "${EVAL_ARGS[@]}" || true
  if [[ -f "${out_json}" ]]; then
    REPORT_PATHS+=("${provider}|${model}|${out_json}")
  fi
done

python3 - "${OUT_DIR}" "${REPORT_PATHS[@]}" <<'PY'
import collections, json, pathlib, sys

out_dir = pathlib.Path(sys.argv[1])
rows = []
for spec in sys.argv[2:]:
    provider, model, path_str = spec.split("|", 2)
    data = json.loads(pathlib.Path(path_str).read_text(encoding="utf-8"))
    results = data.get("results", [])
    total_time = sum(r.get("duration_secs", 0) for r in results)
    fps = [r.get("error_fingerprint", "") for r in results if not r.get("passed") and r.get("error_fingerprint")]
    top_fp = collections.Counter(fps).most_common(1)[0][0] if fps else "none"
    rows.append({
        "model": model,
        "provider": provider,
        "passed": data.get("passed", 0),
        "total": data.get("total", 0),
        "pass_at_1": round(float(data.get("pass_at_1", 0.0)), 4),
        "total_time_secs": total_time,
        "top_error_fingerprint": top_fp,
    })

rows.sort(key=lambda r: (-r["pass_at_1"], r["total_time_secs"]))
(out_dir / "benchmark-report.json").write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")

md = [
    "# Multi-Model Benchmark Leaderboard",
    "",
    "| Model | Provider | Passed | Total | Pass@1 | Total Time (s) | Top Error Fingerprint |",
    "|-------|----------|--------|-------|--------|----------------|-----------------------|",
]
for r in rows:
    pct = f"{r['pass_at_1'] * 100:.1f}%"
    md.append(
        f"| `{r['model']}` | `{r['provider']}` | {r['passed']} | {r['total']} | {pct} | {r['total_time_secs']} | `{r['top_error_fingerprint']}` |"
    )
text = "\n".join(md) + "\n"
(out_dir / "benchmark-report.md").write_text(text, encoding="utf-8")
print(text, end="")
PY
