#!/usr/bin/env bash
set -euo pipefail

# Enforces repository structure, crates-first modularity, connection pooling, and OSS hygiene.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

FAIL=0

fail() {
  echo "[ARCH ERROR] $1" >&2
  FAIL=1
}

# 1. Required top-level directories
for dir in crates services ui infra docs scripts .github .beads .codegraph; do
  [[ -d "${dir}" ]] || fail "Missing required directory: ${dir}"
done
[[ -f "ui/components.json" ]] || fail "Missing shadcn/ui config: ui/components.json"

# 2. Required multi-agent files
for file in AGENTS.md CLAUDE.md .github/copilot-instructions.md .pi/rules.md .codex/instructions.md .antigravity/rules.md; do
  [[ -f "${file}" ]] || fail "Missing agent config file: ${file}"
done

# 3. Forbid direct raw client/pool construction outside crates/app-pools
scan_forbidden() {
  local pattern="$1"
  local label="$2"
  local matches
  matches="$(grep -rnE --include='*.rs' --exclude-dir='tests' "${pattern}" crates services 2>/dev/null \
    | grep -v '^crates/app-pools/' \
    | grep -v '^crates/app-migrations/' \
    | grep -v '#\[cfg(test)\]' || true)"
  if [[ -n "${matches}" ]]; then
    fail "${label} outside crates/app-pools:\n${matches}"
  fi
}

scan_forbidden 'reqwest::Client::new\(' 'Direct reqwest::Client::new() forbidden; use app_pools::HttpClientPool'
scan_forbidden 'Database::connect\(' 'Direct Database::connect() forbidden; use app_pools::DbPool'
scan_forbidden 'async_nats::connect\(' 'Direct async_nats::connect() forbidden; use app_pools::QueuePool'
scan_forbidden 'redis::Client::open\(' 'Direct redis::Client::open() forbidden; use app_pools::RedisPool'
scan_forbidden 'sqlx::PgPool::connect' 'Direct PgPool::connect forbidden; use app_pools::DbPool'

# 4. Ensure services only depend on crates/* (never cross-import another service)
if grep -rnE 'services/' services/*/Cargo.toml >/dev/null 2>&1; then
  fail "Microservices must NOT depend on other services; extract shared code into crates/*"
fi

if [[ "${FAIL}" -ne 0 ]]; then
  exit 1
fi
echo "[ARCH OK] Repository structure, layering, and enforced connection pooling verified."
