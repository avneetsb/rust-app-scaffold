#!/usr/bin/env bash
set -euo pipefail

# Multi-App Solo Host Pack: clones this scaffold into an isolated app directory with unique
# PROJECT_NAME and non-conflicting ingress/studio ports so multiple personal apps coexist on one host.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

NAME=""
DEST=""
HTTP_PORT="8090"
HTTPS_PORT="8453"
STUDIO_PORT="3199"
STRIP_DEMO=0
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: ./scripts/new-app-instance.sh --name <slug> --dest <dir> [options]

Options:
  --name <slug>          Unique lowercase project slug (e.g. ledger-app)
  --dest <dir>           Target directory for the new app instance
  --http-port <port>     Host HTTP port (default: 8090)
  --https-port <port>    Host HTTPS port (default: 8453)
  --studio-port <port>   Localhost Studio port (default: 3199)
  --strip-demo           Remove throwaway Scaffold Demo inside the new instance
  --dry-run              Validate inputs and preview actions without writing files
  -h, --help             Show this help
EOF
}

validate_port() {
  local label="$1"
  local val="$2"
  if [[ ! "${val}" =~ ^[0-9]+$ ]] || (( val < 1024 || val > 65535 )); then
    echo "[INSTANCE ERROR] Invalid ${label} port '${val}' (must be 1024..=65535)." >&2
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

while [[ $# -gt 0 ]]; do
  case "$1" in
    --name) NAME="${2:-}"; shift 2 ;;
    --dest) DEST="${2:-}"; shift 2 ;;
    --http-port) HTTP_PORT="${2:-}"; shift 2 ;;
    --https-port) HTTPS_PORT="${2:-}"; shift 2 ;;
    --studio-port) STUDIO_PORT="${2:-}"; shift 2 ;;
    --strip-demo) STRIP_DEMO=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[INSTANCE ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ -z "${NAME}" || -z "${DEST}" ]]; then
  echo "[INSTANCE ERROR] --name and --dest are required." >&2
  usage
  exit 1
fi

if [[ ! "${NAME}" =~ ^[a-z][a-z0-9-]{1,40}$ ]]; then
  echo "[INSTANCE ERROR] Invalid --name '${NAME}' (use lowercase letters, digits, hyphens)." >&2
  exit 1
fi

validate_port "http" "${HTTP_PORT}"
validate_port "https" "${HTTPS_PORT}"
validate_port "studio" "${STUDIO_PORT}"

if [[ "${HTTP_PORT}" == "${HTTPS_PORT}" || "${HTTP_PORT}" == "${STUDIO_PORT}" || "${HTTPS_PORT}" == "${STUDIO_PORT}" ]]; then
  echo "[INSTANCE ERROR] --http-port, --https-port, and --studio-port must all be distinct." >&2
  exit 1
fi

if [[ "${DRY_RUN}" -eq 0 && -d "${DEST}" ]] && [[ -n "$(ls -A "${DEST}" 2>/dev/null || true)" ]]; then
  echo "[INSTANCE ERROR] Destination '${DEST}' already exists and is non-empty." >&2
  exit 1
fi

cat <<EOF
New Solo App Instance Plan:
  NAME        = ${NAME}
  DEST        = ${DEST}
  HTTP_PORT   = ${HTTP_PORT}
  HTTPS_PORT  = ${HTTPS_PORT}
  STUDIO_PORT = ${STUDIO_PORT}
  STRIP_DEMO  = ${STRIP_DEMO}
EOF

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] No files written."
  exit 0
fi

mkdir -p "${DEST}"
tar \
  --exclude='./.git' \
  --exclude='./target' \
  --exclude='./ui/node_modules' \
  --exclude='./ui/dist' \
  --exclude='./.env' \
  --exclude='./backups' \
  --exclude='./.snapshots' \
  --exclude='./.factory-tx' \
  -C "${ROOT_DIR}" -cf - . | tar -C "${DEST}" -xf -

cp -f "${DEST}/.env.example" "${DEST}/.env"
upsert_env "${DEST}/.env" "PROJECT_NAME" "${NAME}"
upsert_env "${DEST}/.env" "INGRESS_HTTP_PORT" "${HTTP_PORT}"
upsert_env "${DEST}/.env" "INGRESS_HTTPS_PORT" "${HTTPS_PORT}"
upsert_env "${DEST}/.env" "STUDIO_PORT" "${STUDIO_PORT}"
upsert_env "${DEST}/.env" "TS_HOSTNAME" "${NAME}"

(
  cd "${DEST}"
  ./scripts/init-project.sh --project "${NAME}"
  if [[ "${STRIP_DEMO}" -eq 1 ]]; then
    ./scripts/remove-demo.sh --apply
  fi
)

echo "[INSTANCE OK] Created isolated app instance '${NAME}' at ${DEST}."
echo "Next steps: cd ${DEST} && docker compose up -d --build"
