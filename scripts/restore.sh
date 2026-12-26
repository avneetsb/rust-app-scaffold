#!/usr/bin/env bash
set -euo pipefail

# 1-Click Personal Restore from a backup archive created by scripts/backup.sh.
if [[ $# -lt 1 ]]; then
  echo "Usage: ./scripts/restore.sh <path/to/backup.tar.gz[.enc]>" >&2
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

ARCHIVE="$1"
if [[ ! -f "${ARCHIVE}" ]]; then
  echo "[RESTORE ERROR] Backup archive not found: ${ARCHIVE}" >&2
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

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

if [[ "${ARCHIVE}" == *.enc ]]; then
  : "${BACKUP_PASSPHRASE:?Set BACKUP_PASSPHRASE to decrypt ${ARCHIVE}}"
  openssl enc -d -aes-256-cbc -pbkdf2 -in "${ARCHIVE}" -out "${WORK_DIR}/backup.tar.gz" -pass env:BACKUP_PASSPHRASE
  tar -xzf "${WORK_DIR}/backup.tar.gz" -C "${WORK_DIR}"
else
  tar -xzf "${ARCHIVE}" -C "${WORK_DIR}"
fi

docker compose exec -T db pg_restore -U "${POSTGRES_USER:-app}" -d "${POSTGRES_DB:-appdb}" --no-owner --no-privileges --clean --if-exists < "${WORK_DIR}/appdb.dump"

PROJ="${PROJECT_NAME:-rust-app-scaffold}"
BLOBS_VOL="${PROJ}_blobs_data"
if [[ -f "${WORK_DIR}/blobs.tar.gz" ]]; then
  docker volume create "${BLOBS_VOL}" >/dev/null
  docker run --rm -v "${BLOBS_VOL}:/data" -v "${WORK_DIR}:/backup:ro" alpine \
    sh -c "find /data -mindepth 1 -delete && tar -xzf /backup/blobs.tar.gz -C /data"
  echo "[RESTORE OK] Restored database and blobs volume '${BLOBS_VOL}' from ${ARCHIVE}"
else
  echo "[RESTORE OK] Restored database from ${ARCHIVE} (no blobs.tar.gz in archive)"
fi
