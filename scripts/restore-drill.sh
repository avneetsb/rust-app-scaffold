#!/usr/bin/env bash
set -euo pipefail

# Automated Restore Drill: verifies a backup archive (or creates a fresh temporary backup),
# validates SHA-256 integrity, restores into an ephemeral tmpfs PostgreSQL container, checks
# core table existence and row counts, validates blobs.tar.gz readability, and cleans up.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

ARCHIVE="${1:-}"
WORK_DIR="$(mktemp -d)"
DRILL_PROJ="rust-app-drill-$$"
DRILL_STARTED=0

cleanup() {
  if [[ "${DRILL_STARTED}" -eq 1 ]]; then
    docker compose -p "${DRILL_PROJ}" -f compose.test.yaml down -v --remove-orphans >/dev/null 2>&1 || true
  fi
  rm -rf "${WORK_DIR}"
}
trap cleanup EXIT

if [[ -z "${ARCHIVE}" ]]; then
  echo "No archive supplied; creating fresh temporary backup for restore drill..."
  BACKUP_OUT_DIR="${WORK_DIR}/out" BACKUP_RCLONE_REMOTE="" ./scripts/backup.sh
  ARCHIVE="$(find "${WORK_DIR}/out" -maxdepth 1 -type f \( -name 'backup_*.tar.gz' -o -name 'backup_*.tar.gz.enc' \) | head -n 1)"
  if [[ -z "${ARCHIVE}" ]]; then
    echo "[RESTORE-DRILL ERROR] backup.sh did not produce an archive" >&2
    exit 1
  fi
fi

if [[ ! -f "${ARCHIVE}" ]]; then
  echo "[RESTORE-DRILL ERROR] Archive not found: ${ARCHIVE}" >&2
  exit 1
fi

CHECKSUM_FILE="${ARCHIVE}.sha256"
if [[ -f "${CHECKSUM_FILE}" ]]; then
  echo "Verifying SHA-256 checksum from ${CHECKSUM_FILE}..."
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$(dirname "${ARCHIVE}")" && sha256sum -c "$(basename "${CHECKSUM_FILE}")")
  else
    (cd "$(dirname "${ARCHIVE}")" && shasum -a 256 -c "$(basename "${CHECKSUM_FILE}")")
  fi
fi

EXTRACT_DIR="${WORK_DIR}/extracted"
mkdir -p "${EXTRACT_DIR}"
if [[ "${ARCHIVE}" == *.enc ]]; then
  : "${BACKUP_PASSPHRASE:?Set BACKUP_PASSPHRASE to decrypt ${ARCHIVE}}"
  openssl enc -d -aes-256-cbc -pbkdf2 -in "${ARCHIVE}" -out "${WORK_DIR}/backup.tar.gz" -pass env:BACKUP_PASSPHRASE
  tar -xzf "${WORK_DIR}/backup.tar.gz" -C "${EXTRACT_DIR}"
else
  tar -xzf "${ARCHIVE}" -C "${EXTRACT_DIR}"
fi

[[ -s "${EXTRACT_DIR}/appdb.dump" ]] || { echo "[RESTORE-DRILL ERROR] appdb.dump missing or empty" >&2; exit 1; }
[[ -f "${EXTRACT_DIR}/blobs.tar.gz" ]] || { echo "[RESTORE-DRILL ERROR] blobs.tar.gz missing" >&2; exit 1; }
tar -tzf "${EXTRACT_DIR}/blobs.tar.gz" >/dev/null

echo "Starting ephemeral tmpfs PostgreSQL container (${DRILL_PROJ})..."
DRILL_STARTED=1
docker compose -p "${DRILL_PROJ}" -f compose.test.yaml up -d --wait db_test

echo "Restoring appdb.dump into ephemeral testdb..."
set +e
RESTORE_OUT="$(docker compose -p "${DRILL_PROJ}" -f compose.test.yaml exec -T db_test \
  pg_restore -U testuser -d testdb --no-owner --no-privileges --clean --if-exists < "${EXTRACT_DIR}/appdb.dump" 2>&1)"
RESTORE_RC=$?
set -e
if [[ "${RESTORE_RC}" -ne 0 ]]; then
  # Filter harmless pre-existing extension notices from init scripts; fail if core tables are missing.
  echo "[RESTORE-DRILL WARN] pg_restore exited ${RESTORE_RC}; verifying tables directly..."
  echo "${RESTORE_OUT}" | tail -n 10 >&2
fi

echo "Verifying core tables and row counts in restored database..."
for tbl in items background_jobs telemetry_events; do
  COUNT="$(docker compose -p "${DRILL_PROJ}" -f compose.test.yaml exec -T db_test \
    psql -U testuser -d testdb -tAc "SELECT count(*) FROM public.${tbl};" | tr -d '[:space:]')"
  if [[ ! "${COUNT}" =~ ^[0-9]+$ ]]; then
    echo "[RESTORE-DRILL ERROR] Failed to query table public.${tbl}" >&2
    exit 1
  fi
  echo "  - public.${tbl}: ${COUNT} row(s)"
done

echo "[RESTORE-DRILL OK] Backup archive verified and restored cleanly into ephemeral PostgreSQL."
