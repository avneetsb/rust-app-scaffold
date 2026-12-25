#!/usr/bin/env bash
set -euo pipefail

# Runs one eval task or a filtered batch from evals/tasks.json inside isolated git worktrees.
# Usage:
#   ./evals/run-eval.sh <task-id> "<agent-command>"
#   ./evals/run-eval.sh --all "<agent-command>" [--report eval-report.json]
#   ./evals/run-eval.sh --tier trap "<agent-command>" [--report eval-report.json]

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TASKS_FILE="${ROOT_DIR}/evals/tasks.json"

MODE="single"
TARGET=""
AGENT_CMD=""
REPORT_FILE=""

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
    MODE="tier"
    TARGET="${2:-}"
    AGENT_CMD="${3:-}"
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
    --report) REPORT_FILE="${2:-}"; shift 2 ;;
    *) echo "Unknown flag: $1" >&2; exit 1 ;;
  esac
done

run_one() {
  local task_id="$1"
  local work_dir
  work_dir="$(mktemp -d)"
  local prompt focus
  prompt="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | .prompt' "${TASKS_FILE}")"
  focus="$(jq -r --arg id "${task_id}" '.[] | select(.id == $id) | .focus' "${TASKS_FILE}")"
  if [[ -z "${prompt}" || "${prompt}" == "null" ]]; then
    echo "Unknown task id: ${task_id}" >&2
    rm -rf "${work_dir}"
    return 1
  fi

  git -C "${ROOT_DIR}" worktree add --detach "${work_dir}" HEAD >/dev/null
  local start_ts end_ts ok=0 fp="unknown"
  start_ts="$(date +%s)"

  (
    cd "${work_dir}"
    export PROMPT_FILE="${work_dir}/.eval-prompt.md"
    cargo factory context --task "${prompt}" --focus "${focus}" --budget 4000 > "${PROMPT_FILE}"
    bash -c "${AGENT_CMD}"
    ./scripts/policy-proxy.sh
    cargo factory verify --fast --json --repair-hints > "${work_dir}/.verify.json"
  ) && ok=1 || ok=0

  end_ts="$(date +%s)"
  if [[ -f "${work_dir}/.verify.json" ]]; then
    fp="$(jq -r '.error_fingerprint // "unknown"' "${work_dir}/.verify.json" 2>/dev/null || echo "unknown")"
  fi
  git -C "${ROOT_DIR}" worktree remove --force "${work_dir}" >/dev/null 2>&1 || rm -rf "${work_dir}"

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
