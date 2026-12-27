#!/usr/bin/env bash
set -euo pipefail

# 2-Strike Autonomous Repair Loop v3 for local/low-cost coding agents.
# Wraps `cargo factory context` (AST v4), isolated `cargo factory tx` worktrees,
# trusted main-repo `policy-proxy.sh --base origin/main` auto-revert, deterministic fixers
# (`cargo fmt`, `env-sync`), resilient non-crashing agent retries, and optional PR creation.

usage() {
  cat <<'EOF'
Usage:
  ./scripts/agent-loop.sh --task "<goal>" --primary "<cmd>" [options]

Options:
  --task "<goal>"       Task description or Bead ID (required)
  --focus <crate>       Optional crate/service/ui focus for AST Context v4
  --primary "<cmd>"     Primary (cheap/local) agent command (reads $PROMPT_FILE / $FEEDBACK_FILE)
  --fallback "<cmd>"    Fallback (stronger) agent command used after 2 identical error fingerprints
  --max-attempts <N>    Maximum repair attempts (default: 5)
  --budget <tokens>     AST context token budget (default: 4000)
  --tx <slug>           Run inside an isolated Git worktree transaction (.factory-tx/<slug>)
  --no-tx               Allow running directly in the current checkout (opt-out)
  --sandbox             Run agent command inside a zero-trust hardened container (--network none)
  --sandbox-net <net>   Docker network for --sandbox (default: none)
  --sandbox-image <img> Container image for --sandbox (default: <project>-tools or rust:1.100-slim-bookworm)
  --open-pr "<title>"   Open/update a GitHub PR via `cargo factory tx pr` when verification passes
  --auto-merge          Pass --auto-merge when opening a PR (requires --open-pr; opt-in)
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
NO_TX=0
SANDBOX=0
SANDBOX_NET="none"
SANDBOX_IMAGE=""
PR_TITLE=""
AUTO_MERGE=0
AUTO_ABORT=0

need_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "Error: $1 requires a value" >&2
    usage >&2
    exit 1
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --task) need_arg "$1" $#; TASK="$2"; shift 2 ;;
    --focus) need_arg "$1" $#; FOCUS="$2"; shift 2 ;;
    --primary) need_arg "$1" $#; PRIMARY="$2"; shift 2 ;;
    --fallback) need_arg "$1" $#; FALLBACK="$2"; shift 2 ;;
    --max-attempts) need_arg "$1" $#; MAX_ATTEMPTS="$2"; shift 2 ;;
    --budget) need_arg "$1" $#; BUDGET="$2"; shift 2 ;;
    --tx) need_arg "$1" $#; TX_SLUG="$2"; shift 2 ;;
    --no-tx) NO_TX=1; shift ;;
    --sandbox) SANDBOX=1; shift ;;
    --sandbox-net) need_arg "$1" $#; SANDBOX_NET="$2"; shift 2 ;;
    --sandbox-image) need_arg "$1" $#; SANDBOX_IMAGE="$2"; shift 2 ;;
    --open-pr) need_arg "$1" $#; PR_TITLE="$2"; shift 2 ;;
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

# Automatically isolate runs in a worktree when opening a PR unless explicitly opted out.
if [[ -n "${PR_TITLE}" && -z "${TX_SLUG}" && "${NO_TX}" -eq 0 ]]; then
  TX_SLUG="loop-$(date +%Y%m%d-%H%M%S)"
fi

if [[ -n "${TX_SLUG}" ]]; then
  cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory tx begin "${TX_SLUG}" --from-origin >/dev/null
  WORK_DIR="${ROOT_DIR}/.factory-tx/${TX_SLUG}"
  echo "[LOOP] Opened worktree transaction: ${WORK_DIR}"
fi

cd "${WORK_DIR}"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${ROOT_DIR}/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export PROMPT_FILE="${WORK_DIR}/.agent-prompt.md"
export FEEDBACK_FILE="${WORK_DIR}/.verify-feedback.json"
CMD_ERR_FILE="$(mktemp)"
EMPTY_ENV_MASK="$(mktemp)"

cleanup_tmp() {
  rm -f "${PROMPT_FILE}" "${FEEDBACK_FILE}" "${CMD_ERR_FILE}" "${EMPTY_ENV_MASK}"
}
trap cleanup_tmp EXIT

record_strike() {
  local fp="$1"
  if [[ "${fp}" == "${LAST_FP}" && "${fp}" != "unknown" ]]; then
    STREAK=$((STREAK + 1))
  else
    LAST_FP="${fp}"
    STREAK=1
  fi
  if [[ "${STREAK}" -ge 2 && "${ESCALATED}" -eq 0 && -n "${FALLBACK}" ]]; then
    echo "[LOOP ESCALATE] 2 identical failures (${fp}); switching to --fallback agent." >&2
    ACTIVE_CMD="${FALLBACK}"
    ESCALATED=1
    STREAK=0
  fi
}

revert_guardrail_edits() {
  # Unstage any staged changes to protected/@generated/secret files first.
  git reset HEAD -- >/dev/null 2>&1 || true

  local base_ref="HEAD"
  if git rev-parse --verify origin/main >/dev/null 2>&1; then
    base_ref="origin/main"
  fi

  local changed
  changed="$({
    git diff --name-only "${base_ref}...HEAD" 2>/dev/null || true
    git diff --name-only HEAD 2>/dev/null || true
    git ls-files --others --exclude-standard 2>/dev/null || true
  } | awk 'NF' | sort -u)"
  [[ -z "${changed}" ]] && return 0

  local openapi_changed=0
  if grep -q '^contracts/openapi/.*\.json$' <<< "${changed}"; then
    openapi_changed=1
  fi

  while IFS= read -r f; do
    [[ -z "${f}" ]] && continue
    local revert=0
    local base_name
    base_name="$(basename "${f}")"
    case "${base_name}" in
      .env|*.pem|*.key|*.p12|*.pfx|id_rsa|id_ed25519|id_ecdsa|unseal-keys.json)
        revert=1
        ;;
      .env.*)
        if [[ "${base_name}" != ".env.example" ]]; then
          revert=1
        fi
        ;;
    esac
    case "${f}" in
      deny.toml|clippy.toml|rust-toolchain.toml|\
      scripts/check-architecture.sh|scripts/policy-proxy.sh|\
      scripts/check-docs.sh|scripts/check-docs-freshness.sh|\
      scripts/check-lifecycle.sh|scripts/check-all.sh|\
      .githooks/*|crates/arch-tests/Cargo.toml|crates/arch-tests/src/lib.rs|\
      crates/xtask/src/verify.rs|crates/xtask/src/migrations_lint.rs|\
      crates/xtask/src/main.rs|crates/xtask/src/tx.rs|crates/xtask/Cargo.toml|\
      .github/workflows/*|infra/github/*)
        revert=1
        ;;
    esac
    if [[ "${revert}" -eq 0 && "${f}" != "Cargo.lock" && "${f}" != "ui/package-lock.json" ]] && [[ -f "${f}" ]] && grep -q '@generated' < <(head -n 3 "${f}"); then
      if [[ "${f}" == ui/src/generated/*.d.ts && "${openapi_changed}" -eq 1 ]]; then
        :
      else
        revert=1
      fi
    fi
    if [[ "${revert}" -eq 1 ]]; then
      if git cat-file -e "${base_ref}:${f}" >/dev/null 2>&1; then
        git checkout "${base_ref}" -- "${f}"
        echo "[LOOP REVERT] Restored protected/@generated/secret file from ${base_ref}: ${f}" >&2
      elif git ls-files --error-unmatch "${f}" >/dev/null 2>&1; then
        git rm -f -- "${f}" >/dev/null 2>&1 || rm -f "${f}"
        echo "[LOOP REVERT] Removed newly committed protected/@generated/secret file: ${f}" >&2
      else
        rm -f "${f}"
        echo "[LOOP REVERT] Removed untracked protected/@generated/secret file: ${f}" >&2
      fi
    fi
  done <<< "${changed}"
}

open_pr_if_requested() {
  if [[ -n "${TX_SLUG}" && -n "${PR_TITLE}" ]]; then
    local pr_args=(tx pr "${TX_SLUG}" --title "${PR_TITLE}")
    if [[ "${AUTO_MERGE}" -eq 1 ]]; then
      pr_args+=(--auto-merge)
    fi
    cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory "${pr_args[@]}"
  fi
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

run_agent_cmd() {
  local cmd="$1"
  if [[ "${SANDBOX}" -eq 0 ]]; then
    bash -c "${cmd}"
    return $?
  fi

  local proj="${PROJECT_NAME:-rust-app-scaffold}"
  local img="${SANDBOX_IMAGE}"
  if [[ -z "${img}" ]]; then
    if docker image inspect "${proj}-tools" >/dev/null 2>&1; then
      img="${proj}-tools"
    elif docker image inspect "rust:1.100-slim-bookworm" >/dev/null 2>&1; then
      img="rust:1.100-slim-bookworm"
    else
      echo "[LOOP ERROR] No sandbox image found. Run: docker compose -f compose.yaml -f compose.tools.yaml --profile tools build tools" >&2
      return 1
    fi
  fi

  local docker_args=(
    run --rm
    --network "${SANDBOX_NET}"
    --cap-drop ALL
    --security-opt no-new-privileges:true
    --read-only
    --tmpfs "/tmp:rw,nosuid"
    --tmpfs "/tmp/sandbox-home:rw,nosuid"
    --memory 2g
    --cpus 2
    -v "${WORK_DIR}:/workspace:rw"
    -w /workspace
    -e HOME=/tmp/sandbox-home
    -e CARGO_HOME=/tmp/sandbox-home/.cargo
    -e PROMPT_FILE=/workspace/.agent-prompt.md
    -e FEEDBACK_FILE=/workspace/.verify-feedback.json
    -e GIT_CONFIG_COUNT=1
    -e GIT_CONFIG_KEY_0=safe.directory
    -e GIT_CONFIG_VALUE_0=/workspace
  )
  # When running inside a .factory-tx/<slug> worktree, mount the main repo .git dir
  # so git status/diff/check-docs-freshness work seamlessly inside the container.
  if [[ -n "${TX_SLUG}" && -d "${ROOT_DIR}/.git/worktrees/${TX_SLUG}" ]]; then
    docker_args+=(
      -v "${ROOT_DIR}/.git:/workspace-git:rw"
      -e "GIT_DIR=/workspace-git/worktrees/${TX_SLUG}"
      -e "GIT_WORK_TREE=/workspace"
    )
  fi
  if [[ -d "${ROOT_DIR}/target" ]]; then
    docker_args+=(
      -v "${ROOT_DIR}/target:/workspace-target:rw"
      -e CARGO_TARGET_DIR=/workspace-target
    )
  fi
  # Mask any .env file with a VirtioFS-safe empty regular file (read-only).
  docker_args+=(-v "${EMPTY_ENV_MASK}:/workspace/.env:ro")
  docker "${docker_args[@]}" "${img}" bash -c "${cmd}"
}

for attempt in $(seq 1 "${MAX_ATTEMPTS}"); do
  echo "[LOOP] Attempt ${attempt}/${MAX_ATTEMPTS} (escalated=${ESCALATED}, sandbox=${SANDBOX})"
  : > "${CMD_ERR_FILE}"
  if ! run_agent_cmd "${ACTIVE_CMD}" 2>"${CMD_ERR_FILE}"; then
    AGENT_ERR="$(cat "${CMD_ERR_FILE}" | head -n 20)"
    echo "[LOOP WARN] agent command failed on attempt ${attempt}: ${AGENT_ERR}" >&2
    python3 - "${AGENT_ERR}" "${FEEDBACK_FILE}" <<'PY'
import json, pathlib, sys
payload = {
    "all_ok": False,
    "error_fingerprint": "agent_exec_error",
    "checks": [{"name": "agent", "ok": False, "summary": "non-zero exit", "errors": sys.argv[1].splitlines()[:10]}],
    "repair_hints": [{"code": "AGENT_EXEC_ERROR", "check": "agent", "cause": "Agent command exited non-zero.", "action": "Retry or escalate to fallback model."}],
}
pathlib.Path(sys.argv[2]).write_text(json.dumps(payload, indent=2), encoding="utf-8")
PY
    record_strike "agent_exec_error"
    continue
  fi

  POLICY_ARGS=(--workdir "${WORK_DIR}")
  if git rev-parse --verify origin/main >/dev/null 2>&1; then
    POLICY_ARGS+=(--base origin/main)
  fi
  if ! POLICY_OUT="$("${ROOT_DIR}/scripts/policy-proxy.sh" "${POLICY_ARGS[@]}" 2>&1)"; then
    echo "[LOOP WARN] policy-proxy rejected edits on attempt ${attempt}; reverting protected/@generated files." >&2
    revert_guardrail_edits
    python3 - "${POLICY_OUT}" "${FEEDBACK_FILE}" <<'PY'
import json, pathlib, sys
payload = {
    "all_ok": False,
    "error_fingerprint": "policy_violation",
    "checks": [{"name": "policy_proxy", "ok": False, "summary": "blocked", "errors": sys.argv[1].splitlines()[:10]}],
    "repair_hints": [{"code": "POLICY_VIOLATION", "check": "policy_proxy", "cause": "Protected guardrail or @generated file modified.", "action": "Protected edits were reverted automatically. Solve the task without editing guardrails.", "card": ".agent/cards/worktree-pr.md"}],
}
pathlib.Path(sys.argv[2]).write_text(json.dumps(payload, indent=2), encoding="utf-8")
PY
    record_strike "policy_violation"
    continue
  fi

  if cargo factory verify --fast --json --repair-hints > "${FEEDBACK_FILE}"; then
    echo "[LOOP OK] Verification passed on attempt ${attempt}/${MAX_ATTEMPTS}."
    open_pr_if_requested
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
      open_pr_if_requested
      exit 0
    fi
  fi

  FP="$(jq -r '.error_fingerprint // "unknown"' "${FEEDBACK_FILE}" 2>/dev/null || echo "unknown")"
  echo "[LOOP FAIL] attempt=${attempt} fingerprint=${FP}" >&2
  record_strike "${FP}"
done

echo "[LOOP FAILED] Exhausted ${MAX_ATTEMPTS} attempts." >&2
if [[ -n "${TX_SLUG}" && "${AUTO_ABORT}" -eq 1 ]]; then
  cargo --manifest-path "${ROOT_DIR}/Cargo.toml" factory tx abort "${TX_SLUG}" || true
  echo "[LOOP] Auto-aborted transaction '${TX_SLUG}'." >&2
fi
exit 1
