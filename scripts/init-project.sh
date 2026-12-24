#!/usr/bin/env bash
set -euo pipefail

# Scaffold/customize the monorepo name and individual microservice names.
# Automatically drives Docker container names, image tags, networks, volumes,
# OpenAPI titles, structured logs, Beads config, Engram config, and the UI header.
# Pure POSIX shell + awk/sed — zero host python/node/rust dependencies required.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

PROJECT_NAME=""
API_GATEWAY_NAME="api-gateway"
EVENT_WORKER_NAME="event-worker"
ML_SERVICE_NAME="ml-service"
MIGRATOR_NAME="migrator"
UI_NAME="ui"
SCAFFOLD_DEMO_NAME="scaffold-demo"
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: ./scripts/init-project.sh --project <slug> [options]

Options:
  --project <slug>   Monorepo/project name (lowercase letters, digits, hyphens)
  --api <slug>       API gateway microservice name (default: api-gateway)
  --worker <slug>    Event worker microservice name (default: event-worker)
  --ml <slug>        ML service microservice name (default: ml-service)
  --migrator <slug>  Migrator microservice name (default: migrator)
  --ui <slug>        UI microservice name (default: ui)
  --demo <slug>      Scaffold Demo microservice name (default: scaffold-demo)
  --dry-run          Print planned changes without writing files
  -h, --help         Show this help
EOF
}

validate_slug() {
  local label="$1"
  local val="$2"
  if [[ ! "${val}" =~ ^[a-z][a-z0-9-]{1,40}$ ]]; then
    echo "[ERROR] Invalid ${label} '${val}'. Use 2-41 chars: lowercase letter, digits, hyphens." >&2
    exit 1
  fi
}

upsert_env() {
  local file="$1"
  local key="$2"
  local val="$3"
  local tmp
  tmp="$(mktemp)"
  awk -v k="${key}" -v v="${val}" '
    BEGIN { found = 0 }
    index($0, k "=") == 1 { print k "=" v; found = 1; next }
    { print }
    END { if (!found) print k "=" v }
  ' "${file}" > "${tmp}"
  mv "${tmp}" "${file}"
}

sync_missing_env() {
  if [[ ! -f .env ]]; then
    cp -f .env.example .env
    return 0
  fi
  local line cleaned key
  while IFS= read -r line || [[ -n "${line}" ]]; do
    case "${line}" in
      ""|\#*) continue ;;
    esac
    cleaned="${line#export }"
    key="${cleaned%%=*}"
    key="$(printf '%s' "${key}" | tr -d '[:space:]')"
    if [[ -n "${key}" ]] && [[ "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
      if ! grep -qE "^(export[[:space:]]+)?${key}=" .env; then
        printf '%s\n' "${line}" >> .env
      fi
    fi
  done < .env.example
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --project) PROJECT_NAME="${2:-}"; shift 2 ;;
    --api) API_GATEWAY_NAME="${2:-}"; shift 2 ;;
    --worker) EVENT_WORKER_NAME="${2:-}"; shift 2 ;;
    --ml) ML_SERVICE_NAME="${2:-}"; shift 2 ;;
    --migrator) MIGRATOR_NAME="${2:-}"; shift 2 ;;
    --ui) UI_NAME="${2:-}"; shift 2 ;;
    --demo) SCAFFOLD_DEMO_NAME="${2:-}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ -z "${PROJECT_NAME}" ]]; then
  echo "[ERROR] --project is required." >&2
  usage
  exit 1
fi

validate_slug "project" "${PROJECT_NAME}"
validate_slug "api" "${API_GATEWAY_NAME}"
validate_slug "worker" "${EVENT_WORKER_NAME}"
validate_slug "ml" "${ML_SERVICE_NAME}"
validate_slug "migrator" "${MIGRATOR_NAME}"
validate_slug "ui" "${UI_NAME}"
validate_slug "demo" "${SCAFFOLD_DEMO_NAME}"

cat <<EOF
Project Naming Configuration:
  PROJECT_NAME       = ${PROJECT_NAME}
  API_GATEWAY_NAME   = ${API_GATEWAY_NAME}
  EVENT_WORKER_NAME  = ${EVENT_WORKER_NAME}
  ML_SERVICE_NAME    = ${ML_SERVICE_NAME}
  MIGRATOR_NAME      = ${MIGRATOR_NAME}
  UI_NAME            = ${UI_NAME}
  SCAFFOLD_DEMO_NAME = ${SCAFFOLD_DEMO_NAME}
Expected Docker container names:
  ${PROJECT_NAME}-${API_GATEWAY_NAME}
  ${PROJECT_NAME}-${EVENT_WORKER_NAME}
  ${PROJECT_NAME}-${ML_SERVICE_NAME}
  ${PROJECT_NAME}-${MIGRATOR_NAME}
  ${PROJECT_NAME}-${UI_NAME}
  ${PROJECT_NAME}-${SCAFFOLD_DEMO_NAME}
  ${PROJECT_NAME}-ingress
  ${PROJECT_NAME}-egress
  ${PROJECT_NAME}-db
  ${PROJECT_NAME}-redis
  ${PROJECT_NAME}-nats
  ${PROJECT_NAME}-openbao
EOF

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] No files modified."
  exit 0
fi

sync_missing_env
upsert_env .env "PROJECT_NAME" "${PROJECT_NAME}"
upsert_env .env "API_GATEWAY_NAME" "${API_GATEWAY_NAME}"
upsert_env .env "EVENT_WORKER_NAME" "${EVENT_WORKER_NAME}"
upsert_env .env "ML_SERVICE_NAME" "${ML_SERVICE_NAME}"
upsert_env .env "MIGRATOR_NAME" "${MIGRATOR_NAME}"
upsert_env .env "UI_NAME" "${UI_NAME}"
upsert_env .env "SCAFFOLD_DEMO_NAME" "${SCAFFOLD_DEMO_NAME}"

if [[ -f .beads/config.yaml ]]; then
  prefix="$(printf '%s' "${PROJECT_NAME}" | awk -F'-' '{ p=""; for (i=1; i<=NF && length(p)<4; i++) if (length($i)>0) p=p substr($i,1,1); print (p=="" ? "app" : p) }')"
  tmp="$(mktemp)"
  awk -v proj="${PROJECT_NAME}" -v pref="${prefix}" '
    /^project:/ { print "project: " proj; next }
    /^issue_prefix:/ { print "issue_prefix: " pref; next }
    { print }
  ' .beads/config.yaml > "${tmp}"
  mv "${tmp}" .beads/config.yaml
fi

if [[ -f .engram/config.json ]]; then
  cat > .engram/config.json <<EOF
{
  "project_name": "${PROJECT_NAME}"
}
EOF
fi

echo "[OK] Updated .env, .beads/config.yaml, and .engram/config.json. Run 'make up' to launch named containers."
