#!/usr/bin/env bash
set -euo pipefail

# Zero-downtime single-owner deploy with pre-deploy snapshot, healthcheck gate, and auto-rollback.
# Usage:
#   ./scripts/deploy-solo.sh [--dry-run] [--prod] [--pull] [--verify-signatures] [--version <tag>] [--profile <name>]... [--skip-build] [--base-url <url>]
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

DRY_RUN=0
PROD=0
PULL_GHCR=0
VERIFY_SIGS=0
APP_VER=""
SKIP_BUILD=0
BASE_URL=""
PROFILES=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --prod) PROD=1; shift ;;
    --pull) PULL_GHCR=1; SKIP_BUILD=1; shift ;;
    --verify-signatures) VERIFY_SIGS=1; shift ;;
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
      echo "Usage: ./scripts/deploy-solo.sh [--dry-run] [--prod] [--pull] [--verify-signatures] [--version <tag>] [--profile <name>]... [--skip-build] [--base-url <url>]"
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
HAS_PUBLIC=0
if [[ ${#PROFILES[@]} -gt 0 ]]; then
  for p in "${PROFILES[@]}"; do
    [[ "${p}" == "public" ]] && HAS_PUBLIC=1
  done
fi
if [[ -z "${BASE_URL}" ]]; then
  if [[ "${HAS_PUBLIC}" -eq 1 && -n "${PUBLIC_DOMAIN:-}" && "${PUBLIC_DOMAIN}" != "localhost" ]]; then
    BASE_URL="https://${PUBLIC_DOMAIN}"
  else
    BASE_URL="http://127.0.0.1:${INGRESS_HTTP_PORT:-8080}"
  fi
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

if [[ "${PROD}" -eq 1 && ! -s "${ROOT_DIR}/infra/openbao/certs/ca/ca.crt" ]]; then
  if [[ "${DRY_RUN}" -eq 1 ]]; then
    echo "[DEPLOY WARN] OpenBao TLS CA cert missing (${ROOT_DIR}/infra/openbao/certs/ca/ca.crt); run ./scripts/init-openbao-prod.sh before live deploy."
  else
    echo "[DEPLOY ERROR] OpenBao TLS CA cert missing: ${ROOT_DIR}/infra/openbao/certs/ca/ca.crt" >&2
    echo "Run './scripts/init-openbao-prod.sh' (and '--init' on first prod boot) first." >&2
    exit 1
  fi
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
PREV_GHCR_REFS=()
PREV_GHCR_ROLLBACKS=()
if [[ "${PULL_GHCR}" -eq 1 ]]; then
  GHCR_BASE="ghcr.io/${GHCR_OWNER:-avneetsb}/${GHCR_REPO:-rust-app-scaffold}"
  GHCR_TAG="${APP_VERSION:-latest}"
  GHCR_SVCS=(db migrator api-gateway event-worker ml-service ui)
  if [[ -d "services/scaffold-demo" ]]; then
    GHCR_SVCS+=(scaffold-demo)
  fi
  for gsvc in "${GHCR_SVCS[@]}"; do
    REF="${GHCR_BASE}/${gsvc}:${GHCR_TAG}"
    RB="${GHCR_BASE}/${gsvc}:rollback"
    if docker image inspect "${REF}" >/dev/null 2>&1; then
      docker tag "${REF}" "${RB}"
      PREV_GHCR_REFS+=("${REF}")
      PREV_GHCR_ROLLBACKS+=("${RB}")
    fi
  done
else
  for svc in "${SERVICES[@]}"; do
    IMG="${PROJ}/${svc}:local"
    RB_IMG="${PROJ}/${svc}:rollback"
    if docker image inspect "${IMG}" >/dev/null 2>&1; then
      docker tag "${IMG}" "${RB_IMG}"
      TAGGED_IMAGES+=("${svc}")
    fi
  done
fi

if command -v cargo >/dev/null 2>&1; then
  cargo factory snapshot --label pre-deploy || echo "[DEPLOY WARN] Pre-deploy snapshot skipped (working tree may be dirty)."
elif [[ "${PULL_GHCR}" -eq 1 ]]; then
  echo "[DEPLOY INFO] Running pre-deploy backup (no host cargo required)..."
  ./scripts/backup.sh || echo "[DEPLOY WARN] Pre-deploy backup skipped (database may not be running yet)."
else
  echo "[DEPLOY INFO] Host cargo not found; skipping git/db factory snapshot (image :rollback tags prepared)."
fi

rollback() {
  echo "[DEPLOY ERROR] Deployment failed — rolling back to :rollback image tags..." >&2
  if [[ "${PULL_GHCR}" -eq 1 ]]; then
    for i in "${!PREV_GHCR_REFS[@]}"; do
      docker tag "${PREV_GHCR_ROLLBACKS[$i]}" "${PREV_GHCR_REFS[$i]}" || true
    done
  else
    for svc in "${TAGGED_IMAGES[@]}"; do
      docker tag "${PROJ}/${svc}:rollback" "${PROJ}/${svc}:local" || true
    done
  fi
  docker compose "${COMPOSE_ARGS[@]}" up -d --no-build --wait || true
  echo "[DEPLOY ROLLBACK] Restored previous images. NOTE: DB migrations are NOT automatically reversed; inspect migration state or restore pre-deploy backup if needed." >&2
  echo "[DEPLOY ROLLBACK] Inspect logs with: docker compose ${COMPOSE_ARGS[*]} logs --tail=100" >&2
  exit 1
}

if [[ "${PULL_GHCR}" -eq 1 ]]; then
  echo "Pulling verified GHCR container images (APP_VERSION=${APP_VERSION:-latest})..."
  docker compose "${COMPOSE_ARGS[@]}" pull || rollback
  if [[ "${VERIFY_SIGS}" -eq 1 ]]; then
    OWNER="${GHCR_OWNER:-avneetsb}"
    REPO_NAME="${GHCR_REPO:-rust-app-scaffold}"
    VER_TAG="${APP_VERSION:-latest}"
    ID_RE="https://github.com/${OWNER}/${REPO_NAME}/.github/workflows/release.yml@refs/tags/.*"
    echo "Verifying Cosign keyless OIDC signatures for ${OWNER}/${REPO_NAME}:${VER_TAG}..."
    for gsvc in api-gateway event-worker ml-service migrator ui db; do
      IMG_REF="ghcr.io/${OWNER}/${REPO_NAME}/${gsvc}:${VER_TAG}"
      if command -v cosign >/dev/null 2>&1; then
        cosign verify \
          --certificate-identity-regexp="${ID_RE}" \
          --certificate-oidc-issuer="https://token.actions.githubusercontent.com" \
          "${IMG_REF}" >/dev/null || rollback
      else
        docker run --rm ghcr.io/sigstore/cosign/cosign:v2.4.3 verify \
          --certificate-identity-regexp="${ID_RE}" \
          --certificate-oidc-issuer="https://token.actions.githubusercontent.com" \
          "${IMG_REF}" >/dev/null || rollback
      fi
      echo "[COSIGN OK] ${IMG_REF}"
    done
  fi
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
