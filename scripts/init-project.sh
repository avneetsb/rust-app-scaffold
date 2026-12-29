#!/usr/bin/env bash
set -euo pipefail

# Scaffold/customize the monorepo name and individual microservice names.
# Automatically drives Docker container names, image tags, networks, volumes,
# OpenAPI titles, structured logs, Beads config, Engram config, and the UI header.
# Pure POSIX shell + awk/sed — zero host python/node/rust dependencies required.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

PROJECT_NAME=""
GH_OWNER=""
GH_REPO=""
GHCR_OWNER=""
GHCR_REPO=""
KEEP_TEMPLATE=0
BOOTSTRAP_GITHUB=0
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
  --project <slug>     Monorepo/project name (lowercase letters, digits, hyphens)
  --owner <handle>     GitHub owner/org for GHCR_OWNER, CODEOWNERS & links (optional)
  --repo <name>        GitHub repository name for links & lowercase GHCR_REPO (defaults to --project)
  --keep-template      Keep infra/github/repo-settings.json is_template=true (default sets false for derived apps)
  --bootstrap-github   Run ./scripts/bootstrap-github-repo.sh after updating files
  --api <slug>         API gateway microservice name (default: api-gateway)
  --worker <slug>      Event worker microservice name (default: event-worker)
  --ml <slug>          ML service microservice name (default: ml-service)
  --migrator <slug>    Migrator microservice name (default: migrator)
  --ui <slug>          UI microservice name (default: ui)
  --demo <slug>        Scaffold Demo microservice name (default: scaffold-demo)
  --dry-run            Print planned changes without writing files
  -h, --help           Show this help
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

validate_github_name() {
  local label="$1"
  local val="$2"
  if [[ ! "${val}" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$ ]]; then
    echo "[ERROR] Invalid GitHub ${label} '${val}'. Use letters, digits, dots, underscores, or hyphens." >&2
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
    --owner) GH_OWNER="${2:-}"; shift 2 ;;
    --repo) GH_REPO="${2:-}"; shift 2 ;;
    --keep-template) KEEP_TEMPLATE=1; shift ;;
    --bootstrap-github) BOOTSTRAP_GITHUB=1; shift ;;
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

if [[ -n "${GH_OWNER}" && -z "${GH_REPO}" ]]; then
  GH_REPO="${PROJECT_NAME}"
fi

validate_slug "project" "${PROJECT_NAME}"
[[ -n "${GH_OWNER}" ]] && validate_github_name "owner" "${GH_OWNER}"
[[ -n "${GH_REPO}" ]] && validate_github_name "repo" "${GH_REPO}"
validate_slug "api" "${API_GATEWAY_NAME}"
validate_slug "worker" "${EVENT_WORKER_NAME}"
validate_slug "ml" "${ML_SERVICE_NAME}"
validate_slug "migrator" "${MIGRATOR_NAME}"
validate_slug "ui" "${UI_NAME}"
validate_slug "demo" "${SCAFFOLD_DEMO_NAME}"

if [[ -n "${GH_OWNER}" ]]; then
  GHCR_OWNER="$(printf '%s' "${GH_OWNER}" | tr '[:upper:]' '[:lower:]')"
fi
if [[ -n "${GH_REPO}" ]]; then
  GHCR_REPO="$(printf '%s' "${GH_REPO}" | tr '[:upper:]' '[:lower:]')"
fi

cat <<EOF
Project Naming Configuration:
  PROJECT_NAME       = ${PROJECT_NAME}
  GH_OWNER / REPO    = ${GH_OWNER:-<unchanged>}/${GH_REPO:-<unchanged>}
  GHCR_OWNER / REPO  = ${GHCR_OWNER:-<unchanged>}/${GHCR_REPO:-<unchanged>}
  KEEP_TEMPLATE      = ${KEEP_TEMPLATE}
  BOOTSTRAP_GITHUB   = ${BOOTSTRAP_GITHUB}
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
for env_file in .env .env.example; do
  [[ -f "${env_file}" ]] || continue
  upsert_env "${env_file}" "PROJECT_NAME" "${PROJECT_NAME}"
  upsert_env "${env_file}" "API_GATEWAY_NAME" "${API_GATEWAY_NAME}"
  upsert_env "${env_file}" "EVENT_WORKER_NAME" "${EVENT_WORKER_NAME}"
  upsert_env "${env_file}" "ML_SERVICE_NAME" "${ML_SERVICE_NAME}"
  upsert_env "${env_file}" "MIGRATOR_NAME" "${MIGRATOR_NAME}"
  upsert_env "${env_file}" "UI_NAME" "${UI_NAME}"
  if grep -q '^SCAFFOLD_DEMO_NAME=' "${env_file}"; then
    upsert_env "${env_file}" "SCAFFOLD_DEMO_NAME" "${SCAFFOLD_DEMO_NAME}"
  fi
  upsert_env "${env_file}" "TS_HOSTNAME" "${PROJECT_NAME}"
done

replace_in_file() {
  local file="$1"
  local old="$2"
  local new="$3"
  [[ -f "${file}" ]] || return 0
  local tmp
  tmp="$(mktemp)"
  awk -v o="${old}" -v n="${new}" '
    {
      out = ""
      rest = $0
      olen = length(o)
      while ((pos = index(rest, o)) > 0) {
        out = out substr(rest, 1, pos - 1) n
        rest = substr(rest, pos + olen)
      }
      print out rest
    }
  ' "${file}" > "${tmp}" && mv "${tmp}" "${file}"
}

if [[ -f compose.test.yaml ]]; then
  replace_in_file compose.test.yaml "name: rust-app-scaffold-test" "name: ${PROJECT_NAME}-test"
fi

for f in \
  compose.yaml \
  compose.prod.yaml \
  compose.llm.yaml \
  compose.studio.yaml \
  compose.backup.yaml \
  crates/xtask/src/compiler.rs \
  scripts/deploy-solo.sh \
  scripts/restore.sh \
  scripts/backup.sh \
  scripts/init-openbao-prod.sh \
  scripts/agent-loop.sh; do
  replace_in_file "${f}" '${PROJECT_NAME:-rust-app-scaffold}' "\${PROJECT_NAME:-${PROJECT_NAME}}"
  replace_in_file "${f}" '${TS_HOSTNAME:-rust-app-scaffold}' "\${TS_HOSTNAME:-${PROJECT_NAME}}"
done

replace_in_file crates/app-config/src/lib.rs '"rust-app-scaffold"' "\"${PROJECT_NAME}\""
replace_in_file ui/src/App.tsx 'meta?.project_name ?? "rust-app-scaffold"' "meta?.project_name ?? \"${PROJECT_NAME}\""
replace_in_file ui/index.html "<title>Enterprise Rust Platform Console</title>" "<title>${PROJECT_NAME} Console</title>"
replace_in_file ui/index.html "Self-hosted pure-Rust Software Factory and single-owner application console." "${PROJECT_NAME} application console."

if [[ -n "${GH_OWNER}" && -n "${GH_REPO}" ]]; then
  upsert_env .env "GHCR_OWNER" "${GHCR_OWNER}"
  upsert_env .env "GHCR_REPO" "${GHCR_REPO}"
  upsert_env .env.example "GHCR_OWNER" "${GHCR_OWNER}"
  upsert_env .env.example "GHCR_REPO" "${GHCR_REPO}"
  replace_in_file compose.ghcr.yaml '${GHCR_OWNER:-avneetsb}' "\${GHCR_OWNER:-${GHCR_OWNER}}"
  replace_in_file compose.ghcr.yaml '${GHCR_REPO:-rust-app-scaffold}' "\${GHCR_REPO:-${GHCR_REPO}}"
  replace_in_file scripts/deploy-solo.sh '${GHCR_OWNER:-avneetsb}' "\${GHCR_OWNER:-${GHCR_OWNER}}"
  replace_in_file scripts/deploy-solo.sh '${GHCR_REPO:-rust-app-scaffold}' "\${GHCR_REPO:-${GHCR_REPO}}"
  replace_in_file .github/CODEOWNERS "@avneetsb" "@${GH_OWNER}"
  replace_in_file .github/ISSUE_TEMPLATE/config.yml "https://github.com/avneetsb/rust-app-scaffold" "https://github.com/${GH_OWNER}/${GH_REPO}"
  replace_in_file CITATION.cff "Enterprise Pure-Rust Application Scaffold" "${PROJECT_NAME}"
  replace_in_file CITATION.cff "https://github.com/example/rust-app-scaffold" "https://github.com/${GH_OWNER}/${GH_REPO}"
  for df in infra/docker/Dockerfile.rust infra/docker/Dockerfile.tools infra/db/Dockerfile ui/Dockerfile; do
    replace_in_file "${df}" "https://github.com/avneetsb/rust-app-scaffold" "https://github.com/${GH_OWNER}/${GH_REPO}"
  done
  for doc in docs/wiki/*.md docs/runbooks/*.md; do
    [[ -f "${doc}" ]] || continue
    replace_in_file "${doc}" "https://github.com/avneetsb/rust-app-scaffold" "https://github.com/${GH_OWNER}/${GH_REPO}"
    replace_in_file "${doc}" "ghcr.io/avneetsb/rust-app-scaffold" "ghcr.io/${GHCR_OWNER}/${GHCR_REPO}"
    replace_in_file "${doc}" "avneetsb/rust-app-scaffold" "${GH_OWNER}/${GH_REPO}"
  done
fi

if [[ "${KEEP_TEMPLATE}" -eq 0 && -f infra/github/repo-settings.json ]]; then
  replace_in_file infra/github/repo-settings.json '"is_template": true' '"is_template": false'
fi

if [[ -f ui/public/manifest.webmanifest ]]; then
  tmp="$(mktemp)"
  awk -v proj="${PROJECT_NAME}" '
    /"name":/ { print "  \"name\": \"" proj "\","; next }
    /"short_name":/ { print "  \"short_name\": \"" substr(proj, 1, 12) "\","; next }
    /"description":/ { print "  \"description\": \"" proj " application console.\","; next }
    { print }
  ' ui/public/manifest.webmanifest > "${tmp}" && mv "${tmp}" ui/public/manifest.webmanifest
fi

if [[ -f .beads/config.yaml ]]; then
  prefix="$(printf '%s' "${PROJECT_NAME}" | awk -F'-' '{ if (NF == 1) { p = substr($1, 1, 2) } else { p=""; for (i=1; i<=NF && length(p)<4; i++) if (length($i)>0) p=p substr($i,1,1) } print (p=="" ? "app" : p) }')"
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

if [[ "${BOOTSTRAP_GITHUB}" -eq 1 && -x ./scripts/bootstrap-github-repo.sh ]]; then
  echo "Running ./scripts/bootstrap-github-repo.sh..."
  ./scripts/bootstrap-github-repo.sh
fi

echo "[OK] Updated .env, compose.test.yaml, manifest, .beads/config.yaml, and .engram/config.json. Run 'make up' to launch named containers."
