#!/usr/bin/env bash
set -euo pipefail

# 1-Click Personal Restore from a backup archive created by scripts/backup.sh.
if [[ $# -lt 1 ]]; then
  echo "Usage: ./scripts/restore.sh <path/to/backup.tar.gz[.enc]>" >&2
  exit 1
fi

ARCHIVE="$1"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

if [[ "${ARCHIVE}" == *.enc ]]; then
  : "${BACKUP_PASSPHRASE:?Set BACKUP_PASSPHRASE to decrypt ${ARCHIVE}}"
  openssl enc -d -aes-256-cbc -pbkdf2 -in "${ARCHIVE}" -out "${WORK_DIR}/backup.tar.gz" -pass env:BACKUP_PASSPHRASE
  tar -xzf "${WORK_DIR}/backup.tar.gz" -C "${WORK_DIR}"
else
  tar -xzf "${ARCHIVE}" -C "${WORK_DIR}"
fi

docker compose exec -T db pg_restore -U "${POSTGRES_USER:-app}" -d "${POSTGRES_DB:-appdb}" --clean --if-exists < "${WORK_DIR}/appdb.dump"
echo "[RESTORE OK] Restored database from ${ARCHIVE}"
