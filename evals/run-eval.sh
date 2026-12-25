#!/usr/bin/env bash
set -euo pipefail

# Runs one eval task from evals/tasks.json inside an isolated git worktree and scores it.
if [[ $# -lt 2 ]]; then
  echo "Usage: ./evals/run-eval.sh <task-id> \"<agent-command>\"" >&2
  exit 1
fi

TASK_ID="$1"
AGENT_CMD="$2"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR="$(mktemp -d)"
trap 'git -C "${ROOT_DIR}" worktree remove --force "${WORK_DIR}" >/dev/null 2>&1 || rm -rf "${WORK_DIR}"' EXIT

PROMPT="$(jq -r --arg id "${TASK_ID}" '.[] | select(.id == $id) | .prompt' "${ROOT_DIR}/evals/tasks.json")"
FOCUS="$(jq -r --arg id "${TASK_ID}" '.[] | select(.id == $id) | .focus' "${ROOT_DIR}/evals/tasks.json")"
[[ -n "${PROMPT}" && "${PROMPT}" != "null" ]] || { echo "Unknown task id: ${TASK_ID}" >&2; exit 1; }

git -C "${ROOT_DIR}" worktree add --detach "${WORK_DIR}" HEAD >/dev/null
cd "${WORK_DIR}"

export PROMPT_FILE="${WORK_DIR}/.eval-prompt.md"
cargo factory context --task "${PROMPT}" --focus "${FOCUS}" --budget 4000 > "${PROMPT_FILE}"

START_TS="$(date +%s)"
bash -c "${AGENT_CMD}"
END_TS="$(date +%s)"

./scripts/policy-proxy.sh
cargo factory verify --json
echo "[EVAL PASS] task=${TASK_ID} duration=$((END_TS - START_TS))s"
