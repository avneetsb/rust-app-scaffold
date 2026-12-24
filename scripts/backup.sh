#!/usr/bin/env bash
set -euo pipefail

# 1-Click Personal Backup: dumps PostgreSQL, blobs_data volume, and metadata into a compressed
# archive under ./backups/. Optional AES-256 encryption when BACKUP_PASSPHRASE is set.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

PROJ="${PROJECT_NAME:-rust-app-scaffold}"
BLOBS_VOL="${PROJ}_blobs_data"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_DIR="${ROOT_DIR}/backups"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

mkdir -p "${OUT_DIR}"
echo "Creating personal backup snapshot (${STAMP}) for project '${PROJ}'..."
docker compose exec -T db pg_dump -U "${POSTGRES_USER:-app}" -Fc "${POSTGRES_DB:-appdb}" > "${WORK_DIR}/appdb.dump"

if docker volume inspect "${BLOBS_VOL}" >/dev/null 2>&1; then
  docker run --rm -v "${BLOBS_VOL}:/data:ro" alpine tar -czf - -C /data . > "${WORK_DIR}/blobs.tar.gz"
  BLOBS_STATUS="included"
else
  # Write an empty valid tar.gz archive so backup layout stays consistent.
  EMPTY_DIR="$(mktemp -d)"
  tar -czf "${WORK_DIR}/blobs.tar.gz" -C "${EMPTY_DIR}" .
  rm -rf "${EMPTY_DIR}"
  BLOBS_STATUS="empty_volume_missing"
fi

cp -f .env.example "${WORK_DIR}/env.example"
{
  echo "timestamp=${STAMP}"
  echo "project_name=${PROJ}"
  echo "postgres_db=${POSTGRES_DB:-appdb}"
  echo "blobs_volume=${BLOBS_VOL}"
  echo "blobs_status=${BLOBS_STATUS}"
} > "${WORK_DIR}/manifest.txt"

ARCHIVE="${OUT_DIR}/backup_${STAMP}.tar.gz"
tar -czf "${ARCHIVE}" -C "${WORK_DIR}" .

if [[ -n "${BACKUP_PASSPHRASE:-}" ]]; then
  openssl enc -aes-256-cbc -pbkdf2 -salt -in "${ARCHIVE}" -out "${ARCHIVE}.enc" -pass env:BACKUP_PASSPHRASE
  rm -f "${ARCHIVE}"
  echo "[BACKUP OK] Encrypted backup written to ${ARCHIVE}.enc (db + blobs:${BLOBS_STATUS})"
else
  echo "[BACKUP OK] Backup written to ${ARCHIVE} (db + blobs:${BLOBS_STATUS})"
fi
