#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

# Non-destructive .env sync (zero host toolchain dependencies; pure POSIX shell).
sync_env_file() {
  if [[ ! -f .env ]]; then
    cp -f .env.example .env
    echo "[ENV-SYNC OK] Created .env from .env.example (update secrets before production use)."
    return 0
  fi

  local added=0
  local pending=""
  while IFS= read -r line || [[ -n "${line}" ]]; do
    case "${line}" in
      ""|\#*) continue ;;
    esac
    local cleaned="${line#export }"
    local key="${cleaned%%=*}"
    key="$(printf '%s' "${key}" | tr -d '[:space:]')"
    if [[ -z "${key}" ]] || [[ ! "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
      continue
    fi
    if ! grep -qE "^(export[[:space:]]+)?${key}=" .env; then
      pending="${pending}${line}"$'\n'
      added=$((added + 1))
    fi
  done < .env.example

  if [[ "${added}" -gt 0 ]]; then
    {
      echo ""
      echo "# Synced from .env.example ($(date -u +%Y-%m-%dT%H:%M:%SZ))"
      printf '%s' "${pending}"
    } >> .env
    echo "[ENV-SYNC OK] Appended ${added} missing key(s) from .env.example to .env (existing values preserved)."
  else
    echo "[ENV-SYNC OK] .env already contains all active keys from .env.example."
  fi
}

sync_env_file

if [[ -d .git && -f .githooks/pre-commit ]]; then
  git config core.hooksPath .githooks || true
  chmod +x .githooks/pre-commit .githooks/pre-push || true
  echo "[HOOKS OK] Installed .githooks/pre-commit + pre-push (docs freshness, secret & policy guard)."
fi

docker compose up -d --build
PORT="${INGRESS_HTTP_PORT:-8080}"
echo "Stack started:"
echo "  UI Console             : http://127.0.0.1:${PORT}/"
echo "  Health / Readiness     : http://127.0.0.1:${PORT}/healthz | /readyz"
echo "  OpenAPI (API Gateway)  : http://127.0.0.1:${PORT}/openapi.json"
echo "  OpenAPI (ML Service)   : http://127.0.0.1:${PORT}/openapi/ml.json"
echo "  OpenAPI (Scaffold Demo): http://127.0.0.1:${PORT}/openapi/demo.json"
echo "  Optional Observability : make up-obs  (http://127.0.0.1:${PORT}/grafana/)"
