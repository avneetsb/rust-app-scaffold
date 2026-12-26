#!/usr/bin/env bash
set -euo pipefail

# Production OpenBao Raft + Internal TLS CA bootstrapper (pure containerized OpenSSL).
# Separates private CA key (host-only), public CA cert (mounted read-only into app services),
# and server cert/key (mounted read-only strictly into OpenBao).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

CERT_DIR="${ROOT_DIR}/infra/openbao/certs"
UNSEAL_FILE="${ROOT_DIR}/infra/openbao/unseal-keys.json"
FORCE=0
DO_INIT=0
DO_UNSEAL=0
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: ./scripts/init-openbao-prod.sh [options]

Options:
  --cert-dir <dir>   Output directory for generated CA/server certs (default: ./infra/openbao/certs)
  --force            Overwrite existing CA/server certificates
  --init             Start prod OpenBao, run operator init, save unseal-keys.json (0600), unseal, enable KVv2
  --unseal           Unseal a sealed prod OpenBao instance using ./infra/openbao/unseal-keys.json
  --dry-run          Preview actions without creating files or touching containers
  -h, --help         Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --cert-dir)
      [[ $# -ge 2 ]] || { echo "[OPENBAO ERROR] --cert-dir requires a path" >&2; exit 1; }
      CERT_DIR="$2"
      shift 2
      ;;
    --force) FORCE=1; shift ;;
    --init) DO_INIT=1; shift ;;
    --unseal) DO_UNSEAL=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[OPENBAO ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

PROJ="${PROJECT_NAME:-rust-app-scaffold}"
if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
  PROJ="${PROJECT_NAME:-rust-app-scaffold}"
fi

# Resolve absolute cert directory so Docker bind mounts always work.
if [[ "${CERT_DIR}" != /* ]]; then
  CERT_DIR="${ROOT_DIR}/${CERT_DIR#./}"
fi

PRIVATE_DIR="${CERT_DIR}/private"
CA_DIR="${CERT_DIR}/ca"
SERVER_DIR="${CERT_DIR}/server"
COMPOSE_ARGS=(-f compose.yaml -f compose.prod.yaml)

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] Project: ${PROJ}"
  echo "[DRY-RUN] Cert directory: ${CERT_DIR}"
  echo "[DRY-RUN]   - Host-only CA key:   ${PRIVATE_DIR}/ca.key (0600, never mounted)"
  echo "[DRY-RUN]   - Public CA cert:     ${CA_DIR}/ca.crt (0644, mounted /openbao/ca:ro)"
  echo "[DRY-RUN]   - Server cert & key:  ${SERVER_DIR}/server.{crt,key} (mounted strictly into openbao)"
  echo "[DRY-RUN] Flags: force=${FORCE} init=${DO_INIT} unseal=${DO_UNSEAL}"
  exit 0
fi

generate_certs() {
  if [[ "${FORCE}" -eq 0 && -s "${CA_DIR}/ca.crt" && -s "${SERVER_DIR}/server.crt" && -s "${SERVER_DIR}/server.key" ]]; then
    echo "[OPENBAO OK] Existing TLS certificates found in ${CERT_DIR} (pass --force to rotate)."
    return 0
  fi

  mkdir -p "${PRIVATE_DIR}" "${CA_DIR}" "${SERVER_DIR}"
  chmod 0700 "${PRIVATE_DIR}"

  echo "Generating internal Root CA (RSA-4096, 10y) and OpenBao server certificate (3y, SAN)..."
  docker run --rm \
    --entrypoint sh \
    -v "${PRIVATE_DIR}:/private" \
    -v "${CA_DIR}:/ca" \
    -v "${SERVER_DIR}:/server" \
    alpine/openssl:latest -eu -c '
      CN_CA="$1"
      cat > /tmp/server-ext.cnf <<EOF
basicConstraints=CA:FALSE
keyUsage=digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:openbao,DNS:localhost,IP:127.0.0.1
EOF
      openssl genrsa -out /private/ca.key 4096
      chmod 0600 /private/ca.key
      openssl req -x509 -new -nodes -key /private/ca.key -sha256 -days 3650 \
        -subj "/CN=${CN_CA}" -out /ca/ca.crt
      chmod 0644 /ca/ca.crt

      openssl genrsa -out /server/server.key 4096
      openssl req -new -key /server/server.key -subj "/CN=openbao" -out /tmp/server.csr
      openssl x509 -req -in /tmp/server.csr -CA /ca/ca.crt -CAkey /private/ca.key \
        -CAcreateserial -out /server/server.crt -days 1095 -sha256 -extfile /tmp/server-ext.cnf
      rm -f /tmp/server.csr /tmp/server-ext.cnf /ca/ca.srl
      chmod 0644 /server/server.crt
      chown 100:1000 /server/server.key 2>/dev/null || true
      chmod 0600 /server/server.key
    ' _ "${PROJ}-openbao-ca"

  chmod 0600 "${PRIVATE_DIR}/ca.key" 2>/dev/null || true
  chmod 0644 "${CA_DIR}/ca.crt" "${SERVER_DIR}/server.crt" 2>/dev/null || true

  if ! docker run --rm --user 100:1000 -v "${SERVER_DIR}:/openbao/certs:ro" alpine test -r /openbao/certs/server.key; then
    echo "[OPENBAO WARN] UID 100 cannot read server.key at mode 0600 (typical on macOS VirtioFS UID mapping); relaxing server.key to 0644 (mounted strictly into openbao only)." >&2
    chmod 0644 "${SERVER_DIR}/server.key"
  fi
  echo "[OPENBAO OK] Generated CA and OpenBao TLS certs under ${CERT_DIR}."
}

extract_unseal_key() {
  if [[ ! -s "${UNSEAL_FILE}" ]]; then
    echo "[OPENBAO ERROR] Unseal keys file missing or empty: ${UNSEAL_FILE}" >&2
    exit 1
  fi
  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["unseal_keys_b64"][0])' "${UNSEAL_FILE}"
}

extract_root_token() {
  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["root_token"])' "${UNSEAL_FILE}"
}

wait_for_tls() {
  local attempts=30
  for i in $(seq 1 "${attempts}"); do
    # /v1/sys/health returns 200 (active), 429 (standby), 501 (uninitialized), or 503 (sealed) over TLS.
    if docker compose "${COMPOSE_ARGS[@]}" exec -T openbao \
      sh -c 'bao status -format=json >/dev/null 2>&1; rc=$?; [ "$rc" -eq 0 ] || [ "$rc" -eq 2 ]' 2>/dev/null; then
      return 0
    fi
    if [[ "${i}" -eq "${attempts}" ]]; then
      echo "[OPENBAO ERROR] OpenBao TLS listener did not become ready in time." >&2
      exit 1
    fi
    sleep 1
  done
}

do_unseal() {
  local unseal_key
  unseal_key="$(extract_unseal_key)"
  echo "Unsealing OpenBao..."
  docker compose "${COMPOSE_ARGS[@]}" exec -T openbao bao operator unseal "${unseal_key}" >/dev/null
  echo "[OPENBAO OK] OpenBao unsealed."
}

do_init() {
  echo "Starting production OpenBao (Raft + TLS)..."
  docker compose "${COMPOSE_ARGS[@]}" up -d --no-deps openbao
  wait_for_tls

  local status_json
  status_json="$(docker compose "${COMPOSE_ARGS[@]}" exec -T openbao bao status -format=json || true)"
  local is_init
  is_init="$(python3 -c 'import json,sys; print(str(json.loads(sys.argv[1]).get("initialized", False)).lower())' "${status_json}")"
  if [[ "${is_init}" == "true" ]]; then
    echo "[OPENBAO OK] OpenBao is already initialized."
  else
    echo "Initializing OpenBao Raft cluster (1 share / threshold 1 for solo operator)..."
    docker compose "${COMPOSE_ARGS[@]}" exec -T openbao \
      bao operator init -key-shares=1 -key-threshold=1 -format=json > "${UNSEAL_FILE}"
    chmod 0600 "${UNSEAL_FILE}"
    echo "[OPENBAO OK] Saved init/unseal keys to ${UNSEAL_FILE} (mode 0600 — store an encrypted offline copy!)."
  fi

  local is_sealed
  is_sealed="$(docker compose "${COMPOSE_ARGS[@]}" exec -T openbao bao status -format=json || true)"
  is_sealed="$(python3 -c 'import json,sys; print(str(json.loads(sys.argv[1]).get("sealed", True)).lower())' "${is_sealed}")"
  if [[ "${is_sealed}" == "true" ]]; then
    do_unseal
  fi

  if [[ -s "${UNSEAL_FILE}" ]]; then
    local root_token
    root_token="$(extract_root_token)"
    docker compose "${COMPOSE_ARGS[@]}" exec -T -e "BAO_TOKEN=${root_token}" openbao \
      sh -eu -c 'bao secrets list -format=json | grep -q "\"secret/\"" || bao secrets enable -path=secret kv-v2'
    echo "[OPENBAO OK] Verified KVv2 secrets engine enabled at secret/."
  fi
}

generate_certs
if [[ "${DO_INIT}" -eq 1 ]]; then
  do_init
elif [[ "${DO_UNSEAL}" -eq 1 ]]; then
  wait_for_tls
  do_unseal
fi
