#!/usr/bin/env bash
set -euo pipefail

# Zero-downtime single-owner deploy with pre-deploy snapshot, healthcheck gate, and auto-rollback.
# Usage:
#   ./scripts/deploy-solo.sh [--dry-run] [--prod] [--pull] [--version <tag>] [--profile <name>]... [--skip-build] [--base-url <url>]
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

DRY_RUN=0
PROD=0
PULL_GHCR=0
APP_VER=""
SKIP_BUILD=0
BASE_URL=""
PROFILES=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --prod) PROD=1; shift ;;
    --pull) PULL_GHCR=1; SKIP_BUILD=1; shift ;;
    --version)
      [[ $# -ge 2 ]] || { echo "[DEPLOY ERROR] --version requires a value" >&2; exit 1; }
      APP_VER="$2"
      shift 2
      ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --profile)
      [[ $# -ge 2 ]] || { echo "[DEPLOY ERROR] --profile requires a value" >&2; exit 1; }
      PROFILES+=("$2")
      shift 2
      ;;
    --base-url)
      [[ $# -ge 2 ]] || { echo "[DEPLOY ERROR] --base-url requires a value" >&2; exit 1; }
      BASE_URL="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: ./scripts/deploy-solo.sh [--dry-run] [--prod] [--pull] [--version <tag>] [--profile <name>]... [--skip-build] [--base-url <url>]"
      exit 0
      ;;
    *)
      echo "[DEPLOY ERROR] Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

PROJ="${PROJECT_NAME:-rust-app-scaffold}"
if [[ -z "${BASE_URL}" ]]; then
  BASE_URL="http://127.0.0.1:${INGRESS_HTTP_PORT:-8080}"
fi

COMPOSE_ARGS=(-f compose.yaml)
if [[ "${PULL_GHCR}" -eq 1 ]]; then
  COMPOSE_ARGS+=(-f compose.ghcr.yaml)
  if [[ -n "${APP_VER}" ]]; then
    export APP_VERSION="${APP_VER}"
  fi
fi
if [[ "${PROD}" -eq 1 ]]; then
  COMPOSE_ARGS+=(-f compose.prod.yaml)
fi
if [[ ${#PROFILES[@]} -gt 0 ]]; then
  for p in "${PROFILES[@]}"; do
    COMPOSE_ARGS+=(--profile "${p}")
  done
fi

echo "Validating Compose configuration (${COMPOSE_ARGS[*]})..."
docker compose "${COMPOSE_ARGS[@]}" config --quiet

SERVICES=(
  "${API_GATEWAY_NAME:-api-gateway}"
  "${EVENT_WORKER_NAME:-event-worker}"
  "${ML_SERVICE_NAME:-ml-service}"
  "${MIGRATOR_NAME:-migrator}"
  "${UI_NAME:-ui}"
)
if [[ "${PROD}" -eq 0 && -d "services/scaffold-demo" ]]; then
  SERVICES+=("${SCAFFOLD_DEMO_NAME:-scaffold-demo}")
fi

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] Would deploy project '${PROJ}' against ${BASE_URL}"
  echo "[DRY-RUN] Compose command: docker compose ${COMPOSE_ARGS[*]}"
  echo "[DRY-RUN] Services to tag for rollback & recreate: ${SERVICES[*]}"
  echo "[DRY-RUN] Steps: config -> snapshot -> tag :rollback -> build(skip=${SKIP_BUILD}) -> migrate -> up --wait -> smoke verify"
  exit 0
fi

TAGGED_IMAGES=()
for svc in "${SERVICES[@]}"; do
  IMG="${PROJ}/${svc}:local"
  RB_IMG="${PROJ}/${svc}:rollback"
  if docker image inspect "${IMG}" >/dev/null 2>&1; then
    docker tag "${IMG}" "${RB_IMG}"
    TAGGED_IMAGES+=("${svc}")
  fi
done

if command -v cargo >/dev/null 2>&1; then
  cargo factory snapshot --label pre-deploy || echo "[DEPLOY WARN] Pre-deploy snapshot skipped (working tree may be dirty)."
else
  echo "[DEPLOY INFO] Host cargo not found; skipping git/db factory snapshot (image :rollback tags prepared)."
fi

rollback() {
  echo "[DEPLOY ERROR] Deployment failed — rolling back to :rollback image tags..." >&2
  for svc in "${TAGGED_IMAGES[@]}"; do
    docker tag "${PROJ}/${svc}:rollback" "${PROJ}/${svc}:local" || true
  done
  docker compose "${COMPOSE_ARGS[@]}" up -d --no-build --wait || true
  echo "[DEPLOY ROLLBACK] Restored previous images. Inspect logs with: docker compose ${COMPOSE_ARGS[*]} logs --tail=100" >&2
  exit 1
}

if [[ "${PULL_GHCR}" -eq 1 ]]; then
  echo "Pulling verified GHCR container images (APP_VERSION=${APP_VERSION:-latest})..."
  docker compose "${COMPOSE_ARGS[@]}" pull || rollback
elif [[ "${SKIP_BUILD}" -eq 0 ]]; then
  echo "Building updated container images..."
  docker compose "${COMPOSE_ARGS[@]}" build || rollback
fi

echo "Running one-shot database migrations..."
docker compose "${COMPOSE_ARGS[@]}" up --no-deps --exit-code-from migrator migrator || rollback

echo "Rolling out services and waiting for healthchecks..."
docker compose "${COMPOSE_ARGS[@]}" up -d --no-build --wait || rollback

echo "Running post-deploy HTTP verification against ${BASE_URL}..."
curl -fsS "${BASE_URL}/healthz" >/dev/null || rollback
curl -fsS "${BASE_URL}/readyz" >/dev/null || rollback
if [[ -n "${OWNER_API_KEY:-}" ]]; then
  curl -fsS -H "X-API-Key: ${OWNER_API_KEY}" "${BASE_URL}/api/v1/meta" >/dev/null || rollback
fi

echo "[DEPLOY OK] Project '${PROJ}' deployed and verified healthy at ${BASE_URL}."
