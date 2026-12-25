#!/usr/bin/env bash
set -euo pipefail

# Deterministic Safe-Edit Policy Proxy for barebones agentic harnesses (Pi, DeepSeek, OpenHands).
# Validates staged or working-tree edits against protected files and blast-radius limits.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

MAX_FILES="${POLICY_MAX_FILES:-12}"
ALLOW_PROTECTED="${POLICY_ALLOW_PROTECTED:-0}"
FAIL=0

CHANGED="$(git diff --name-only HEAD 2>/dev/null || true)"
[[ -z "${CHANGED}" ]] && { echo "[POLICY OK] No modified tracked files."; exit 0; }

COUNT="$(echo "${CHANGED}" | wc -l | tr -d ' ')"
if [[ "${COUNT}" -gt "${MAX_FILES}" && "${POLICY_ALLOW_LARGE:-0}" != "1" ]]; then
  echo "[POLICY WARN] ${COUNT} files changed (limit ${MAX_FILES}). Set POLICY_ALLOW_LARGE=1 for planned refactors." >&2
fi

if [[ "${ALLOW_PROTECTED}" != "1" ]]; then
  for f in ${CHANGED}; do
    case "${f}" in
      deny.toml|scripts/check-architecture.sh|scripts/policy-proxy.sh)
        echo "[POLICY ERROR] Protected guardrail file modified without POLICY_ALLOW_PROTECTED=1: ${f}" >&2
        FAIL=1
        ;;
    esac
    if [[ "${f}" != "Cargo.lock" && "${f}" != "ui/package-lock.json" ]] && [[ -f "${f}" ]] && grep -q '@generated' < <(head -n 3 "${f}"); then
      echo "[POLICY ERROR] Manual edit to @generated file forbidden: ${f} (re-run generator instead)" >&2
      FAIL=1
    fi
  done
fi

if [[ "${FAIL}" -ne 0 ]]; then
  exit 1
fi
echo "[POLICY OK] ${COUNT} modified file(s) passed safe-edit policy."
