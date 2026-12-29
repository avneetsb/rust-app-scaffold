#!/usr/bin/env bash
set -euo pipefail

# Runs real-container integration tests against ephemeral tmpfs-backed compose.test.yaml stack.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

PROJECT_SLUG="${PROJECT_NAME:-}"
if [[ -z "${PROJECT_SLUG}" ]]; then
  for env_file in .env .env.example; do
    if [[ -f "${env_file}" ]]; then
      PROJECT_SLUG="$(awk -F= '/^PROJECT_NAME=/{print $2; exit}' "${env_file}" | tr -d '[:space:]')"
      [[ -n "${PROJECT_SLUG}" ]] && break
    fi
  done
fi
PROJECT_SLUG="${PROJECT_SLUG:-rust-app-scaffold}"

PROJECT="${PROJECT_SLUG}-test"
TOOLS_IMAGE="${PROJECT_SLUG}-tools:local"
COMPOSE=(docker compose -p "${PROJECT}" -f compose.test.yaml)

cleanup() {
  echo "[INTEGRATION] Tearing down ephemeral stack..."
  "${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1 || true
}
trap cleanup EXIT

if ! docker image inspect "${TOOLS_IMAGE}" >/dev/null 2>&1; then
  echo "[INTEGRATION] Building tools container image (${TOOLS_IMAGE})..."
  docker build -t "${TOOLS_IMAGE}" -f infra/docker/Dockerfile.tools .
fi

echo "[INTEGRATION] Starting ephemeral tmpfs stack (Postgres+pgvector, Valkey, NATS)..."
"${COMPOSE[@]}" up -d --build --wait

echo "[INTEGRATION] Executing app-testkit::integration_ephemeral inside tools container..."
docker run --rm \
  --network "${PROJECT}_test_net" \
  -v "${ROOT_DIR}:/workspace" \
  -v "${PROJECT_SLUG}_cargo_registry:/usr/local/cargo/registry" \
  -v "${PROJECT_SLUG}_cargo_git:/usr/local/cargo/git" \
  -w /workspace \
  -e CARGO_HOME=/usr/local/cargo \
  -e DATABASE_URL="postgres://testuser:testpass@db_test:5432/testdb" \
  -e REDIS_URL="redis://redis_test:6379/0" \
  -e NATS_URL="nats://nats_test:4222" \
  "${TOOLS_IMAGE}" \
  cargo test -p app-testkit --test integration_ephemeral -- --ignored --nocapture --test-threads=1

echo "[INTEGRATION OK] All real-container integration tests passed."
