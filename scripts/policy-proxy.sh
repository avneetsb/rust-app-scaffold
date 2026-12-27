#!/usr/bin/env bash
set -euo pipefail

# Deterministic Safe-Edit Policy Proxy v2 for barebones agentic harnesses.
# Validates committed (--base <ref>), uncommitted tracked, and untracked edits against
# protected guardrail files, secret filenames, @generated files, and blast-radius limits.
SCRIPT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR=""
BASE_REF=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --base)
      [[ $# -ge 2 ]] || { echo "[POLICY ERROR] --base requires a git ref argument" >&2; exit 1; }
      BASE_REF="$2"
      shift 2
      ;;
    --workdir)
      [[ $# -ge 2 ]] || { echo "[POLICY ERROR] --workdir requires a directory argument" >&2; exit 1; }
      WORK_DIR="$2"
      shift 2
      ;;
    --help|-h)
      echo "Usage: ./scripts/policy-proxy.sh [--base <git-ref>] [--workdir <dir>]"
      exit 0
      ;;
    *)
      echo "[POLICY ERROR] Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -n "${WORK_DIR}" ]]; then
  cd "${WORK_DIR}"
else
  cd "${SCRIPT_ROOT}"
fi

MAX_FILES="${POLICY_MAX_FILES:-12}"
ALLOW_PROTECTED="${POLICY_ALLOW_PROTECTED:-0}"
ALLOW_GENERATED="${POLICY_ALLOW_GENERATED:-0}"
FAIL=0

CHANGED="$({
  if [[ -n "${BASE_REF}" ]]; then
    git diff --name-only "${BASE_REF}...HEAD" 2>/dev/null || true
  fi
  git diff --name-only HEAD 2>/dev/null || true
  git ls-files --others --exclude-standard 2>/dev/null || true
} | awk 'NF' | sort -u)"

[[ -z "${CHANGED}" ]] && { echo "[POLICY OK] No modified tracked or untracked files."; exit 0; }

COUNT="$(printf '%s\n' "${CHANGED}" | wc -l | tr -d ' ')"
if [[ "${COUNT}" -gt "${MAX_FILES}" && "${POLICY_ALLOW_LARGE:-0}" != "1" ]]; then
  echo "[POLICY WARN] ${COUNT} files changed (limit ${MAX_FILES}). Set POLICY_ALLOW_LARGE=1 for planned refactors." >&2
fi

OPENAPI_CHANGED=0
if grep -q '^contracts/openapi/.*\.json$' <<< "${CHANGED}"; then
  OPENAPI_CHANGED=1
fi

while IFS= read -r f; do
  [[ -z "${f}" ]] && continue
  # Always block secret files regardless of POLICY_ALLOW_PROTECTED.
  base_name="$(basename "${f}")"
  case "${base_name}" in
    .env|*.pem|*.key|*.p12|*.pfx|id_rsa|id_ed25519|id_ecdsa|unseal-keys.json)
      echo "[POLICY ERROR] Refusing secret file change: ${f}" >&2
      FAIL=1
      ;;
    .env.*)
      if [[ "${base_name}" != ".env.example" ]]; then
        echo "[POLICY ERROR] Refusing secret env file change: ${f}" >&2
        FAIL=1
      fi
      ;;
  esac

  if [[ "${ALLOW_PROTECTED}" != "1" ]]; then
    case "${f}" in
      deny.toml|clippy.toml|rust-toolchain.toml|\
      scripts/check-architecture.sh|scripts/policy-proxy.sh|\
      scripts/check-docs.sh|scripts/check-docs-freshness.sh|\
      scripts/check-lifecycle.sh|scripts/check-all.sh|\
      .githooks/*|crates/arch-tests/Cargo.toml|crates/arch-tests/src/lib.rs|\
      crates/xtask/src/verify.rs|crates/xtask/src/migrations_lint.rs|\
      crates/xtask/src/main.rs|crates/xtask/src/tx.rs|crates/xtask/Cargo.toml|\
      .github/workflows/*|infra/github/*)
        echo "[POLICY ERROR] Protected guardrail file modified without POLICY_ALLOW_PROTECTED=1: ${f}" >&2
        FAIL=1
        ;;
    esac

    if [[ "${f}" != "Cargo.lock" && "${f}" != "ui/package-lock.json" ]] && [[ -f "${f}" ]] && grep -q '@generated' < <(head -n 3 "${f}"); then
      if [[ "${f}" == ui/src/generated/*.d.ts && ( "${OPENAPI_CHANGED}" -eq 1 || "${ALLOW_GENERATED}" == "1" ) ]]; then
        :
      else
        echo "[POLICY ERROR] Manual edit to @generated file forbidden: ${f} (re-run generator instead)" >&2
        FAIL=1
      fi
    fi
  fi
done <<< "${CHANGED}"

if [[ "${FAIL}" -ne 0 ]]; then
  exit 1
fi
echo "[POLICY OK] ${COUNT} modified file(s) passed safe-edit policy."
