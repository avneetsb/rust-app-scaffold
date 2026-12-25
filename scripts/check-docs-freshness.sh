#!/usr/bin/env bash
set -euo pipefail

# Enforces documentation freshness in two modes:
#   1. Structural (always): crates, services, migrations, and top-level docs/*.md are indexed.
#   2. Change-coupled (--staged | --range A..B): code/config/infra changes require doc updates
#      unless DOCS_EXEMPT_REASON is set or [skip-docs] appears in the latest commit subject.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

MODE="structural"
RANGE=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --staged)
      MODE="staged"
      shift
      ;;
    --range)
      [[ $# -ge 2 ]] || { echo "Error: --range requires <base>..<head>" >&2; exit 1; }
      MODE="range"
      RANGE="$2"
      shift 2
      ;;
    *)
      echo "Usage: ./scripts/check-docs-freshness.sh [--staged | --range <base>..<head>]" >&2
      exit 1
      ;;
  esac
done

FAIL=0
fail() {
  echo "[DOCS-FRESHNESS ERROR] $1" >&2
  FAIL=1
}

# --- 1. Structural inventory sync checks ---
CTX="docs/context/PROJECT_CONTEXT.md"
for dir in crates/*; do
  [[ -d "${dir}" ]] || continue
  name="$(basename "${dir}")"
  if ! grep -Fq "\`${name}\`" "${CTX}" && ! grep -Fw "${name}" "${CTX}"; then
    fail "Crate '${name}' is not documented in ${CTX}"
  fi
done

for dir in services/*; do
  [[ -d "${dir}" ]] || continue
  name="$(basename "${dir}")"
  if [[ "${name}" == "scaffold-demo" && ! -d "services/scaffold-demo" ]]; then
    continue
  fi
  if ! grep -Fq "\`${name}\`" "${CTX}" && ! grep -Fw "${name}" "${CTX}"; then
    fail "Service '${name}' is not documented in ${CTX}"
  fi
done

MIG_DOC="docs/MIGRATION.md"
for mig in crates/app-migrations/src/m*.rs; do
  [[ -f "${mig}" ]] || continue
  base="$(basename "${mig}")"
  prefix="${base%%_*}"
  if ! grep -Fw "${prefix}" "${MIG_DOC}"; then
    fail "Migration '${base}' (${prefix}) is not documented in ${MIG_DOC}"
  fi
done

DOCS_INDEX="docs/README.md"
for doc in docs/*.md; do
  [[ -f "${doc}" ]] || continue
  base="$(basename "${doc}")"
  [[ "${base}" == "README.md" ]] && continue
  if ! grep -Fq "${base}" "${DOCS_INDEX}"; then
    fail "Top-level guide 'docs/${base}' is not linked in ${DOCS_INDEX}"
  fi
done

# --- 2. Change-coupled enforcement (--staged or --range) ---
check_change_coupling() {
  local changed="$1"
  [[ -z "${changed}" ]] && return 0

  if [[ -n "${DOCS_EXEMPT_REASON:-}" ]]; then
    echo "[DOCS-FRESHNESS INFO] Exempted via DOCS_EXEMPT_REASON: ${DOCS_EXEMPT_REASON}"
    return 0
  fi

  if [[ "${MODE}" == "range" && -n "${RANGE}" ]]; then
    local range_msgs
    range_msgs="$(git log --format=%s "${RANGE}" 2>/dev/null || true)"
    if [[ "${range_msgs}" == *"[skip-docs]"* ]]; then
      echo "[DOCS-FRESHNESS INFO] Exempted via [skip-docs] commit marker in range."
      return 0
    fi
  fi

  local code_changed=""
  local docs_changed=""
  while IFS= read -r f; do
    [[ -z "${f}" ]] && continue
    case "${f}" in
      docs/*|README.md|CHANGELOG.md|AGENTS.md|CLAUDE.md|CONTRIBUTING.md|SECURITY.md)
        docs_changed="${docs_changed}${f}\n"
        ;;
      crates/*|services/*|ui/src/*|ui/index.html|ui/Dockerfile|infra/*|compose*.yaml|.env.example|Cargo.toml|deny.toml|scripts/*|.github/workflows/*)
        code_changed="${code_changed}${f}\n"
        ;;
    esac
  done <<< "${changed}"

  if [[ -n "${code_changed}" && -z "${docs_changed}" ]]; then
    fail "Code/config/infra changes detected with NO documentation update (docs/*, README.md, CHANGELOG.md, or AGENTS.md). Update docs or set DOCS_EXEMPT_REASON."
  fi
}

if [[ "${MODE}" == "staged" ]]; then
  STAGED="$(git diff --cached --name-only 2>/dev/null || true)"
  check_change_coupling "${STAGED}"
elif [[ "${MODE}" == "range" ]]; then
  if [[ -n "${RANGE}" ]]; then
    DIFF_FILES="$(git diff --name-only "${RANGE}" 2>/dev/null || true)"
    check_change_coupling "${DIFF_FILES}"
  fi
fi

if [[ "${FAIL}" -ne 0 ]]; then
  exit 1
fi
echo "[DOCS-FRESHNESS OK] Structural inventory synced (${MODE} check passed)."
