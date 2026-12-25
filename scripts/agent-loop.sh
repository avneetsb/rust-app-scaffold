#!/usr/bin/env bash
set -euo pipefail

# 2-Strike Autonomous Repair Loop for local/low-cost coding agents.
# Wraps `cargo factory context`, optional `cargo factory tx`, `policy-proxy.sh`,
# and `cargo factory verify --fast --json --repair-hints`.
# Escalates from --primary to --fallback after 2 consecutive identical error fingerprints.

usage() {
  cat <<'EOF'
Usage:
  ./scripts/agent-loop.sh --task "<goal>" [options]

Options:
  --task "<goal>"       Task description or Bead ID (required)
  --focus <crate>       Optional crate/service focus for AST Context v2
  --primary "<cmd>"     Primary (cheap/local) agent command (reads $PROMPT_FILE / $FEEDBACK_FILE)
  --fallback "<cmd>"    Fallback (stronger) agent command used after 2 identical error fingerprints
  --max-attempts <N>    Maximum repair attempts (default: 5)
  --budget <tokens>     AST context token budget (default: 4000)
  --tx <slug>           Run inside an isolated Git worktree transaction (.factory-tx/<slug>)
  --auto-abort          Abort the transaction worktree automatically if all attempts fail
  --help                Show this help and exit
EOF
}

TASK=""
FOCUS=""
PRIMARY=""
FALLBACK=""
MAX_ATTEMPTS=5
BUDGET=4000
TX_SLUG=""
AUTO_ABORT=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --task) TASK="${2:-}"; shift 2 ;;
    --focus) FOCUS="${2:-}"; shift 2 ;;
    --primary) PRIMARY="${2:-}"; shift 2 ;;
    --fallback) FALLBACK="${2:-}"; shift 2 ;;
    --max-attempts) MAX_ATTEMPTS="${2:-5}"; shift 2 ;;
    --budget) BUDGET="${2:-4000}"; shift 2 ;;
    --tx) TX_SLUG="${2:-}"; shift 2 ;;
    --auto-abort) AUTO_ABORT=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

[[ -n "${TASK}" ]] || { echo "Error: --task is required" >&2; usage >&2; exit 1; }
[[ -n "${PRIMARY}" ]] || { echo "Error: --primary command is required" >&2; usage >&2; exit 1; }

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR="${ROOT_DIR}"

if [[ -n "${TX_SLUG}" ]]; then
  cargo factory tx begin "${TX_SLUG}" >/dev/null
  WORK_DIR="${ROOT_DIR}/.factory-tx/${TX_SLUG}"
  echo "[LOOP] Opened worktree transaction: ${WORK_DIR}"
fi

cd "${WORK_DIR}"

export PROMPT_FILE="${WORK_DIR}/.agent-prompt.md"
export FEEDBACK_FILE="${WORK_DIR}/.verify-feedback.json"

CTX_ARGS=(--task "${TASK}" --budget "${BUDGET}")
if [[ -n "${FOCUS}" ]]; then
  CTX_ARGS+=(--focus "${FOCUS}")
fi
cargo factory context "${CTX_ARGS[@]}" > "${PROMPT_FILE}"

LAST_FP=""
STREAK=0
ACTIVE_CMD="${PRIMARY}"
ESCALATED=0

for attempt in $(seq 1 "${MAX_ATTEMPTS}"); do
  echo "[LOOP] Attempt ${attempt}/${MAX_ATTEMPTS} (escalated=${ESCALATED})"
  bash -c "${ACTIVE_CMD}"

  if ! ./scripts/policy-proxy.sh; then
    echo "[LOOP WARN] policy-proxy rejected edits on attempt ${attempt}" >&2
  fi

  if cargo factory verify --fast --json --repair-hints > "${FEEDBACK_FILE}"; then
    echo "[LOOP OK] Verification passed on attempt ${attempt}/${MAX_ATTEMPTS}."
    rm -f "${PROMPT_FILE}" "${FEEDBACK_FILE}"
    exit 0
  fi

  FP="$(jq -r '.error_fingerprint // "unknown"' "${FEEDBACK_FILE}" 2>/dev/null || echo "unknown")"
  echo "[LOOP FAIL] attempt=${attempt} fingerprint=${FP}" >&2

  if [[ "${FP}" == "${LAST_FP}" && "${FP}" != "unknown" ]]; then
    STREAK=$((STREAK + 1))
  else
    LAST_FP="${FP}"
    STREAK=1
  fi

  if [[ "${STREAK}" -ge 2 && "${ESCALATED}" -eq 0 && -n "${FALLBACK}" ]]; then
    echo "[LOOP ESCALATE] 2 identical failures (${FP}); switching to --fallback agent." >&2
    ACTIVE_CMD="${FALLBACK}"
    ESCALATED=1
    STREAK=0
  fi
done

echo "[LOOP FAILED] Exhausted ${MAX_ATTEMPTS} attempts." >&2
if [[ -n "${TX_SLUG}" && "${AUTO_ABORT}" -eq 1 ]]; then
  cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory tx abort "${TX_SLUG}" || true
  echo "[LOOP] Auto-aborted transaction '${TX_SLUG}'." >&2
fi
exit 1
