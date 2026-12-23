#!/usr/bin/env bash
set -euo pipefail

# Scaffold/customize the monorepo name and individual microservice names.
# Automatically drives Docker container names, image tags, networks, volumes,
# OpenAPI titles, structured logs, and the UI header.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

PROJECT_NAME=""
API_GATEWAY_NAME="api-gateway"
EVENT_WORKER_NAME="event-worker"
ML_SERVICE_NAME="ml-service"
MIGRATOR_NAME="migrator"
UI_NAME="ui"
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

while [[ $# -gt 0 ]]; do
  case "$1" in
    --project) PROJECT_NAME="${2:-}"; shift 2 ;;
    --api) API_GATEWAY_NAME="${2:-}"; shift 2 ;;
    --worker) EVENT_WORKER_NAME="${2:-}"; shift 2 ;;
    --ml) ML_SERVICE_NAME="${2:-}"; shift 2 ;;
    --migrator) MIGRATOR_NAME="${2:-}"; shift 2 ;;
    --ui) UI_NAME="${2:-}"; shift 2 ;;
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

cat <<EOF
Project Naming Configuration:
  PROJECT_NAME      = ${PROJECT_NAME}
  API_GATEWAY_NAME  = ${API_GATEWAY_NAME}
  EVENT_WORKER_NAME = ${EVENT_WORKER_NAME}
  ML_SERVICE_NAME   = ${ML_SERVICE_NAME}
  MIGRATOR_NAME     = ${MIGRATOR_NAME}
  UI_NAME           = ${UI_NAME}
Expected Docker container names:
  ${PROJECT_NAME}-${API_GATEWAY_NAME}
  ${PROJECT_NAME}-${EVENT_WORKER_NAME}
  ${PROJECT_NAME}-${ML_SERVICE_NAME}
  ${PROJECT_NAME}-${MIGRATOR_NAME}
  ${PROJECT_NAME}-${UI_NAME}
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

if [[ ! -f .env ]]; then
  cp -f .env.example .env
fi

python3 - "${PROJECT_NAME}" "${API_GATEWAY_NAME}" "${EVENT_WORKER_NAME}" "${ML_SERVICE_NAME}" "${MIGRATOR_NAME}" "${UI_NAME}" <<'PY'
import pathlib, re, sys

proj, api, worker, ml, migrator, ui = sys.argv[1:]
updates = {
    "PROJECT_NAME": proj,
    "API_GATEWAY_NAME": api,
    "EVENT_WORKER_NAME": worker,
    "ML_SERVICE_NAME": ml,
    "MIGRATOR_NAME": migrator,
    "UI_NAME": ui,
}

env_path = pathlib.Path(".env")
text = env_path.read_text()
for k, v in updates.items():
    pat = re.compile(rf"^{k}=.*$", re.MULTILINE)
    if pat.search(text):
        text = pat.sub(f"{k}={v}", text)
    else:
        text = f"{k}={v}\n" + text
env_path.write_text(text)

beads_path = pathlib.Path(".beads/config.yaml")
if beads_path.exists():
    btext = beads_path.read_text()
    btext = re.sub(r"^project:.*$", f"project: {proj}", btext, flags=re.MULTILINE)
    prefix = "".join(part[0] for part in proj.split("-") if part)[:4] or "app"
    btext = re.sub(r"^issue_prefix:.*$", f"issue_prefix: {prefix}", btext, flags=re.MULTILINE)
    beads_path.write_text(btext)
PY

echo "[OK] Updated .env and .beads/config.yaml. Run 'docker compose up -d --build' to launch named containers."
