#!/usr/bin/env bash
set -euo pipefail

# Runs real-container integration tests against ephemeral tmpfs-backed compose.test.yaml stack.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

PROJECT="rust-app-scaffold-test"
COMPOSE=(docker compose -p "${PROJECT}" -f compose.test.yaml)

cleanup() {
  echo "[INTEGRATION] Tearing down ephemeral stack..."
  "${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "[INTEGRATION] Starting ephemeral tmpfs stack (Postgres+pgvector, Valkey, NATS)..."
"${COMPOSE[@]}" up -d --build --wait

echo "[INTEGRATION] Executing app-testkit::integration_ephemeral inside tools container..."
docker run --rm \
  --network "${PROJECT}_test_net" \
  -v "${ROOT_DIR}:/workspace" \
  -v "rust-app-scaffold_cargo_registry:/usr/local/cargo/registry" \
  -v "rust-app-scaffold_cargo_git:/usr/local/cargo/git" \
  -w /workspace \
  -e CARGO_HOME=/usr/local/cargo \
  -e DATABASE_URL="postgres://testuser:testpass@db_test:5432/testdb" \
  -e REDIS_URL="redis://redis_test:6379/0" \
  -e NATS_URL="nats://nats_test:4222" \
  rust-app-scaffold-tools:latest \
  cargo test -p app-testkit --test integration_ephemeral -- --ignored --nocapture --test-threads=1

echo "[INTEGRATION OK] All real-container integration tests passed."
