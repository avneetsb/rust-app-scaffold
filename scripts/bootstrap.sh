#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if [[ ! -f .env ]]; then
  cp -f .env.example .env
  echo "Created .env from .env.example (update secrets before production use)."
fi

docker compose up -d --build
echo "Stack started. Ingress: http://127.0.0.1:${INGRESS_HTTP_PORT:-8080}/healthz"
echo "OpenAPI (API Gateway): http://127.0.0.1:${INGRESS_HTTP_PORT:-8080}/openapi.json"
echo "OpenAPI (ML Service):  http://127.0.0.1:${INGRESS_HTTP_PORT:-8080}/openapi/ml.json"
