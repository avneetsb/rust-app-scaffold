#!/usr/bin/env bash
set -euo pipefail

# Production readiness doctor for single-owner deployments (zero secret values printed).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

ERRORS=0
WARNS=0

pass() { printf '[OK]   %s\n' "$1"; }
warn() { printf '[WARN] %s\n' "$1"; WARNS=$((WARNS + 1)); }
fail() { printf '[FAIL] %s\n' "$1"; ERRORS=$((ERRORS + 1)); }

echo "=== Production Readiness Doctor ==="

# 1. OpenBao TLS CA certificate
if [[ -s "${ROOT_DIR}/infra/openbao/certs/ca/ca.crt" ]]; then
  pass "OpenBao TLS CA cert present (infra/openbao/certs/ca/ca.crt)"
else
  fail "OpenBao TLS CA cert missing — run ./scripts/init-openbao-prod.sh"
fi

# 2. APP_ENV check
if [[ "${APP_ENV:-development}" == "production" ]]; then
  pass "APP_ENV=production"
else
  warn "APP_ENV is '${APP_ENV:-unset}' (compose.prod.yaml forces production inside containers)"
fi

# 3. Non-default secrets presence (boolean checks only; values never printed)
check_secret() {
  local name="$1"
  local val="${!name:-}"
  shift
  if [[ -z "${val}" ]]; then
    fail "${name} is empty/unset"
    return
  fi
  for bad in "$@"; do
    if [[ "${val}" == "${bad}" ]]; then
      fail "${name} is still using a known default/placeholder value"
      return
    fi
  done
  pass "${name} is set and non-default"
}

check_secret POSTGRES_PASSWORD "change-me-in-openbao" "postgres" "password"
check_secret OWNER_API_KEY "dev-owner-api-key-change-me" "change-me"
check_secret WEBHOOK_SIGNING_SECRET "dev-webhook-signing-secret-change-me" "change-me"
check_secret OWNER_SESSION_SECRET "dev-owner-session-secret-change-me-32b" "change-me"
if [[ -n "${OWNER_PASSWORD_HASH:-}" ]]; then
  pass "OWNER_PASSWORD_HASH (Argon2id) is configured"
elif [[ -n "${OWNER_PASSWORD:-}" && "${OWNER_PASSWORD}" != "change-me" && "${OWNER_PASSWORD}" != "admin" ]]; then
  warn "Using plaintext OWNER_PASSWORD; prefer Argon2id OWNER_PASSWORD_HASH in production"
else
  fail "Neither OWNER_PASSWORD_HASH nor a non-default OWNER_PASSWORD is set"
fi

# 4. Compose config validation
if docker compose -f compose.yaml -f compose.prod.yaml --profile tailnet --profile public config --quiet >/dev/null 2>&1; then
  pass "compose.yaml + compose.prod.yaml validate cleanly"
else
  fail "compose.yaml + compose.prod.yaml failed validation"
fi

# 5. Disk free space (KB)
AVAIL_KB="$(df -Pk "${ROOT_DIR}" | awk 'NR==2 {print $4}')"
if [[ "${AVAIL_KB}" =~ ^[0-9]+$ ]]; then
  AVAIL_GB="$((AVAIL_KB / 1024 / 1024))"
  if [[ "${AVAIL_KB}" -lt 1048576 ]]; then
    fail "Low disk space: < 1 GiB free (${AVAIL_KB} KiB)"
  elif [[ "${AVAIL_KB}" -lt 5242880 ]]; then
    warn "Limited disk space: ~${AVAIL_GB} GiB free (recommend >= 5 GiB)"
  else
    pass "Disk space healthy: ~${AVAIL_GB} GiB free"
  fi
fi

# 6. Backup recency
LATEST_BACKUP="$(find "${ROOT_DIR}/backups" -maxdepth 1 -type f \( -name 'backup_*.tar.gz' -o -name 'backup_*.tar.gz.enc' \) 2>/dev/null | sort | tail -n 1 || true)"
if [[ -z "${LATEST_BACKUP}" ]]; then
  warn "No backup archive found under backups/ — run make backup"
else
  RECENT="$(find "${LATEST_BACKUP}" -mtime -7 2>/dev/null || true)"
  if [[ -n "${RECENT}" ]]; then
    pass "Recent backup present (< 7 days old): $(basename "${LATEST_BACKUP}")"
  else
    warn "Latest backup is older than 7 days: $(basename "${LATEST_BACKUP}")"
  fi
fi

# 7. Off-site backup configuration
if [[ -n "${BACKUP_PASSPHRASE:-}" && ( -n "${RESTIC_REPOSITORY:-}" || -n "${BACKUP_RCLONE_REMOTE:-}" ) ]]; then
  pass "Encrypted off-site backup settings detected"
elif [[ -n "${RESTIC_REPOSITORY:-}" || -n "${BACKUP_RCLONE_REMOTE:-}" ]]; then
  warn "Off-site remote set; ensure BACKUP_PASSPHRASE or RESTIC_PASSWORD is configured"
else
  warn "No off-site backup remote configured (opt in via --profile backup)"
fi

echo "=== Summary: ${ERRORS} failure(s), ${WARNS} warning(s) ==="
[[ "${ERRORS}" -eq 0 ]]
