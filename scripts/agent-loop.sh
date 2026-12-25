#!/usr/bin/env bash
set -euo pipefail

# 2-Strike Autonomous Repair Loop v2 for local/low-cost coding agents.
# Wraps `cargo factory context`, optional `cargo factory tx`, hardened `policy-proxy.sh`
# auto-revert, zero-LLM deterministic fixers (`cargo fmt`, `env-sync`),
# `cargo factory verify --fast --json --repair-hints`, and optional PR creation.

usage() {
  cat <<'EOF'
Usage:
  ./scripts/agent-loop.sh --task "<goal>" [options]

Options:
  --task "<goal>"       Task description or Bead ID (required)
  --focus <crate>       Optional crate/service focus for AST Context v3
  --primary "<cmd>"     Primary (cheap/local) agent command (reads $PROMPT_FILE / $FEEDBACK_FILE)
  --fallback "<cmd>"    Fallback (stronger) agent command used after 2 identical error fingerprints
  --max-attempts <N>    Maximum repair attempts (default: 5)
  --budget <tokens>     AST context token budget (default: 4000)
  --tx <slug>           Run inside an isolated Git worktree transaction (.factory-tx/<slug>)
  --open-pr "<title>"   Open/update a GitHub PR via `cargo factory tx pr` when verification passes
  --auto-merge          Pass --auto-merge when opening a PR (requires --open-pr)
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
PR_TITLE=""
AUTO_MERGE=0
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
    --open-pr) PR_TITLE="${2:-}"; shift 2 ;;
    --auto-merge) AUTO_MERGE=1; shift ;;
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
  cargo factory tx begin "${TX_SLUG}" --from-origin >/dev/null
  WORK_DIR="${ROOT_DIR}/.factory-tx/${TX_SLUG}"
  echo "[LOOP] Opened worktree transaction: ${WORK_DIR}"
fi

cd "${WORK_DIR}"

export PROMPT_FILE="${WORK_DIR}/.agent-prompt.md"
export FEEDBACK_FILE="${WORK_DIR}/.verify-feedback.json"

revert_guardrail_edits() {
  local changed
  changed="$({
    git diff --name-only HEAD 2>/dev/null || true
    git ls-files --others --exclude-standard 2>/dev/null || true
  } | awk 'NF' | sort -u)"
  [[ -z "${changed}" ]] && return 0

  while IFS= read -r f; do
    [[ -z "${f}" ]] && continue
    case "${f}" in
      deny.toml|scripts/check-architecture.sh|scripts/policy-proxy.sh|\
      .githooks/*|crates/arch-tests/src/lib.rs|.github/workflows/*|infra/github/*)
        if git ls-files --error-unmatch "${f}" >/dev/null 2>&1; then
          git checkout -- "${f}"
          echo "[LOOP REVERT] Restored protected file: ${f}" >&2
        else
          rm -f "${f}"
          echo "[LOOP REVERT] Removed untracked protected file: ${f}" >&2
        fi
        ;;
    esac
  done <<< "${changed}"
}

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

  if ! POLICY_OUT="$(./scripts/policy-proxy.sh 2>&1)"; then
    echo "[LOOP WARN] policy-proxy rejected edits on attempt ${attempt}; reverting protected files." >&2
    revert_guardrail_edits
    python3 - "${POLICY_OUT}" "${FEEDBACK_FILE}" <<'PY'
import json, pathlib, sys
payload = {
    "all_ok": False,
    "error_fingerprint": "policy_violation",
    "checks": [{"name": "policy_proxy", "ok": False, "summary": "blocked", "errors": sys.argv[1].splitlines()[:10]}],
    "repair_hints": [{"code": "POLICY_VIOLATION", "check": "policy_proxy", "cause": "Protected guardrail file modified.", "action": "Protected edits were reverted automatically. Solve the task without editing guardrails.", "card": ".agent/cards/worktree-pr.md"}],
}
pathlib.Path(sys.argv[2]).write_text(json.dumps(payload, indent=2), encoding="utf-8")
PY
    continue
  fi

  if cargo factory verify --fast --json --repair-hints > "${FEEDBACK_FILE}"; then
    echo "[LOOP OK] Verification passed on attempt ${attempt}/${MAX_ATTEMPTS}."
    rm -f "${PROMPT_FILE}" "${FEEDBACK_FILE}"
    if [[ -n "${TX_SLUG}" && -n "${PR_TITLE}" ]]; then
      PR_ARGS=(tx pr "${TX_SLUG}" --title "${PR_TITLE}")
      if [[ "${AUTO_MERGE}" -eq 1 ]]; then
        PR_ARGS+=(--auto-merge)
      fi
      cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory "${PR_ARGS[@]}"
    fi
    exit 0
  fi

  # Zero-LLM deterministic auto-fixers for formatting and .env drift
  AUTO_FIXED=0
  if jq -e '.repair_hints[]? | select(.code == "RUSTFMT")' "${FEEDBACK_FILE}" >/dev/null 2>&1; then
    echo "[LOOP AUTOFIX] Running cargo fmt --all" >&2
    cargo fmt --all || true
    AUTO_FIXED=1
  fi
  if jq -e '.repair_hints[]? | select(.code == "ENV_SYNC")' "${FEEDBACK_FILE}" >/dev/null 2>&1; then
    echo "[LOOP AUTOFIX] Running cargo factory env-sync" >&2
    cargo factory env-sync || true
    AUTO_FIXED=1
  fi
  if [[ "${AUTO_FIXED}" -eq 1 ]]; then
    if cargo factory verify --fast --json --repair-hints > "${FEEDBACK_FILE}"; then
      echo "[LOOP OK] Verification passed after deterministic auto-fix on attempt ${attempt}/${MAX_ATTEMPTS}."
      rm -f "${PROMPT_FILE}" "${FEEDBACK_FILE}"
      if [[ -n "${TX_SLUG}" && -n "${PR_TITLE}" ]]; then
        PR_ARGS=(tx pr "${TX_SLUG}" --title "${PR_TITLE}")
        if [[ "${AUTO_MERGE}" -eq 1 ]]; then
          PR_ARGS+=(--auto-merge)
        fi
        cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory "${PR_ARGS[@]}"
      fi
      exit 0
    fi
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
