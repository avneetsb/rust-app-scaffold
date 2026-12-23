#!/usr/bin/env bash
set -euo pipefail

# Dev seed helper for OpenBao KVv2 secrets (run inside network or via docker compose exec).
BAO_ADDR="${OPENBAO_ADDR:-http://openbao:8200}"
BAO_TOKEN="${OPENBAO_TOKEN:-dev-root-token-change-in-prod}"

curl -fsS -X POST "${BAO_ADDR}/v1/secret/data/app/db" \
  -H "X-Vault-Token: ${BAO_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"data":{"password":"change-me-in-openbao"}}' >/dev/null

echo "Seeded dev secret at secret/app/db"
