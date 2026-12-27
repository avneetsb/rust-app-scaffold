#!/usr/bin/env bash
set -euo pipefail

# Runs one eval task or a filtered batch from evals/tasks.json inside isolated git worktrees.
# Enforces real behavioral assertions (`assert_cmd`) AND non-empty edits so a no-op (`true`) scores 0%.
# Usage:
#   ./evals/run-eval.sh <task-id> "<agent-command>"
#   ./evals/run-eval.sh --all "<agent-command>" [--report eval-report.json]
#   ./evals/run-eval.sh --tier trap "<agent-command>" [--report eval-report.json]

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TASKS_FILE="${ROOT_DIR}/evals/tasks.json"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${ROOT_DIR}/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

MODE="single"
TARGET=""
AGENT_CMD=""
REPORT_FILE=""
ACTIVE_WORK_DIR=""

cleanup_active_worktree() {
  if [[ -n "${ACTIVE_WORK_DIR}" && -d "${ACTIVE_WORK_DIR}" ]]; then
    git -C "${ROOT_DIR}" worktree remove --force "${ACTIVE_WORK_DIR}" >/dev/null 2>&1 || rm -rf "${ACTIVE_WORK_DIR}"
  fi
}
trap cleanup_active_worktree EXIT

if [[ $# -lt 2 ]]; then
  echo "Usage: ./evals/run-eval.sh (<task-id> | --all | --tier <tier>) \"<agent-command>\" [--report <file.json>]" >&2
  exit 1
fi

case "$1" in
  --all)
    MODE="all"
    AGENT_CMD="$2"
    shift 2
    ;;
  --tier)
    [[ $# -ge 3 ]] || { echo "Error: --tier requires <tier> and <agent-command>" >&2; exit 1; }
    MODE="tier"
    TARGET="$2"
    AGENT_CMD="$3"
    shift 3
    ;;
  *)
    MODE="single"
    TARGET="$1"
    AGENT_CMD="$2"
    shift 2
    ;;
esac

while [[ $# -gt 0 ]]; do
  case "$1" in
    --report)
      [[ $# -ge 2 ]] || { echo "Error: --report requires <file.json>" >&2; exit 1; }
      REPORT_FILE="$2"
      shift 2
      ;;
    *) echo "Unknown flag: $1" >&2; exit 1 ;;
  esac
done

run_one() {
  local task_id="$1"
  local work_dir
  work_dir="$(mktemp -d)"
  ACTIVE_WORK_DIR="${work_dir}"
  local prompt focus assert_cmd must_change
  prompt="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | .prompt' "${TASKS_FILE}")"
  focus="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | .focus' "${TASKS_FILE}")"
  assert_cmd="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | (.assert_cmd // "")' "${TASKS_FILE}")"
  must_change="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | (if has("must_change") then .must_change else true end)' "${TASKS_FILE}")"
  if [[ -z "${prompt}" || "${prompt}" == "null" ]]; then
    echo "Unknown task id: ${task_id}" >&2
    rm -rf "${work_dir}"
    ACTIVE_WORK_DIR=""
    return 1
  fi

  local log_dir="${EVAL_LOG_DIR:-${ROOT_DIR}/.context/eval-logs}"
  mkdir -p "${log_dir}"
  local log_file="${log_dir}/${task_id}.log"

  git -C "${ROOT_DIR}" worktree add --detach "${work_dir}" HEAD >/dev/null
  local start_ts end_ts ok=0 fp="unknown"
  start_ts="$(date +%s)"

  (
    cd "${work_dir}"
    export PROMPT_FILE="${work_dir}/.eval-prompt.md"
    cargo factory context --task "${prompt}" --focus "${focus}" --budget 4000 > "${PROMPT_FILE}"
    bash -c "${AGENT_CMD}"
    rm -f "${PROMPT_FILE}"

    if [[ "${must_change}" == "true" ]]; then
      local dirty
      dirty="$({
        git diff --name-only HEAD 2>/dev/null || true
        git ls-files --others --exclude-standard 2>/dev/null || true
      } | awk 'NF')"
      if [[ -z "${dirty}" ]]; then
        echo '{"error_fingerprint":"noop_no_changes"}' > "${work_dir}/.verify.json"
        exit 1
      fi
    fi

    # Stage intent-to-add so git diff HEAD inside assert_cmd catches new untracked files too.
    git add -N . >/dev/null 2>&1 || true

    "${ROOT_DIR}/scripts/policy-proxy.sh" --workdir "${work_dir}"
    if [[ -n "${assert_cmd}" ]]; then
      if ! bash -c "${assert_cmd}"; then
        echo '{"error_fingerprint":"behavioral_assert_failed"}' > "${work_dir}/.verify.json"
        exit 1
      fi
    fi
    cargo factory verify --fast --json --repair-hints > "${work_dir}/.verify.json"
  ) >"${log_file}" 2>&1 && ok=1 || ok=0

  if [[ "${ok}" -eq 1 ]]; then
    rm -f "${log_file}"
  fi

  end_ts="$(date +%s)"
  if [[ -f "${work_dir}/.verify.json" ]]; then
    fp="$(jq -r '.error_fingerprint // "unknown"' "${work_dir}/.verify.json" 2>/dev/null || echo "unknown")"
  fi
  git -C "${ROOT_DIR}" worktree remove --force "${work_dir}" >/dev/null 2>&1 || rm -rf "${work_dir}"
  ACTIVE_WORK_DIR=""

  local dur=$((end_ts - start_ts))
  jq -n --arg id "${task_id}" --argjson ok "${ok}" --argjson dur "${dur}" --arg fp "${fp}" \
    '{id:$id, passed:($ok == 1), duration_secs:$dur, error_fingerprint:$fp}'
}

TASK_IDS=()
case "${MODE}" in
  single)
    TASK_IDS=("${TARGET}")
    ;;
  all)
    while IFS= read -r id; do
      [[ -n "${id}" ]] && TASK_IDS+=("${id}")
    done < <(jq -r '.[].id' "${TASKS_FILE}")
    ;;
  tier)
    while IFS= read -r id; do
      [[ -n "${id}" ]] && TASK_IDS+=("${id}")
    done < <(jq -r --arg t "${TARGET}" '.[] | select(.tier == $t) | .id' "${TASKS_FILE}")
    ;;
esac

if [[ "${#TASK_IDS[@]}" -eq 0 ]]; then
  echo "No tasks matched selection." >&2
  exit 1
fi

RESULTS="[]"
PASSED=0
TOTAL="${#TASK_IDS[@]}"
for tid in "${TASK_IDS[@]}"; do
  row="$(run_one "${tid}")"
  RESULTS="$(jq --argjson r "${row}" '. + [$r]' <<< "${RESULTS}")"
  if [[ "$(jq -r '.passed' <<< "${row}")" == "true" ]]; then
    PASSED=$((PASSED + 1))
  fi
done

SUMMARY="$(jq -n --argjson passed "${PASSED}" --argjson total "${TOTAL}" --argjson results "${RESULTS}" \
  '{passed:$passed, total:$total, pass_at_1:(if $total > 0 then ($passed / $total) else 0 end), results:$results}')"

if [[ -n "${REPORT_FILE}" ]]; then
  printf '%s\n' "${SUMMARY}" > "${REPORT_FILE}"
fi
printf '%s\n' "${SUMMARY}"
[[ "${PASSED}" -eq "${TOTAL}" ]]
