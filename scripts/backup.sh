#!/usr/bin/env bash
set -euo pipefail

# 1-Click Personal Backup: dumps PostgreSQL, blobs_data volume, and metadata into a compressed
# archive under ./backups/ (or $BACKUP_OUT_DIR). Supports optional AES-256 encryption via
# BACKUP_PASSPHRASE, SHA-256 checksum manifest, and off-machine sync via containerized rclone.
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
OUT_DIR="${BACKUP_OUT_DIR:-${ROOT_DIR}/backups}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

mkdir -p "${OUT_DIR}"
echo "Creating personal backup snapshot (${STAMP}) for project '${PROJ}'..."
docker compose exec -T db pg_dump -U "${POSTGRES_USER:-app}" -Fc "${POSTGRES_DB:-appdb}" > "${WORK_DIR}/appdb.dump"
if [[ ! -s "${WORK_DIR}/appdb.dump" ]]; then
  echo "[BACKUP ERROR] pg_dump produced an empty archive!" >&2
  exit 1
fi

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

FINAL_ARCHIVE="${ARCHIVE}"
if [[ -n "${BACKUP_PASSPHRASE:-}" ]]; then
  openssl enc -aes-256-cbc -pbkdf2 -salt -in "${ARCHIVE}" -out "${ARCHIVE}.enc" -pass env:BACKUP_PASSPHRASE
  rm -f "${ARCHIVE}"
  FINAL_ARCHIVE="${ARCHIVE}.enc"
  echo "[BACKUP OK] Encrypted backup written to ${FINAL_ARCHIVE} (db + blobs:${BLOBS_STATUS})"
else
  echo "[BACKUP OK] Backup written to ${FINAL_ARCHIVE} (db + blobs:${BLOBS_STATUS})"
fi

CHECKSUM_FILE="${FINAL_ARCHIVE}.sha256"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$(dirname "${FINAL_ARCHIVE}")" && sha256sum "$(basename "${FINAL_ARCHIVE}")") > "${CHECKSUM_FILE}"
else
  (cd "$(dirname "${FINAL_ARCHIVE}")" && shasum -a 256 "$(basename "${FINAL_ARCHIVE}")") > "${CHECKSUM_FILE}"
fi
echo "[BACKUP OK] Checksum manifest written to ${CHECKSUM_FILE}"

# Optional off-machine encrypted upload via containerized rclone.
if [[ -n "${BACKUP_RCLONE_REMOTE:-}" ]]; then
  if [[ -z "${BACKUP_PASSPHRASE:-}" && "${BACKUP_ALLOW_UNENCRYPTED_REMOTE:-0}" != "1" ]]; then
    echo "[BACKUP ERROR] Refusing off-machine upload without BACKUP_PASSPHRASE (set BACKUP_ALLOW_UNENCRYPTED_REMOTE=1 to override)." >&2
    exit 1
  fi
  RCLONE_CFG="${BACKUP_RCLONE_CONFIG:-${HOME}/.config/rclone/rclone.conf}"
  if [[ ! -f "${RCLONE_CFG}" ]]; then
    echo "[BACKUP ERROR] rclone config not found at ${RCLONE_CFG}" >&2
    exit 1
  fi
  echo "Uploading backup + checksum to remote '${BACKUP_RCLONE_REMOTE}' via rclone container..."
  docker run --rm \
    -v "${RCLONE_CFG}:/config/rclone/rclone.conf:ro" \
    -v "${OUT_DIR}:/backups:ro" \
    rclone/rclone:latest \
    copy "/backups/$(basename "${FINAL_ARCHIVE}")" "${BACKUP_RCLONE_REMOTE}"
  docker run --rm \
    -v "${RCLONE_CFG}:/config/rclone/rclone.conf:ro" \
    -v "${OUT_DIR}:/backups:ro" \
    rclone/rclone:latest \
    copy "/backups/$(basename "${CHECKSUM_FILE}")" "${BACKUP_RCLONE_REMOTE}"
  echo "[BACKUP OK] Off-machine sync completed to ${BACKUP_RCLONE_REMOTE}"
fi

# Optional local backup retention pruning (positive integer days).
if [[ -n "${BACKUP_RETENTION_DAYS:-}" ]]; then
  if [[ "${BACKUP_RETENTION_DAYS}" =~ ^[0-9]+$ ]] && [[ "${BACKUP_RETENTION_DAYS}" -gt 0 ]]; then
    echo "Pruning local backups older than ${BACKUP_RETENTION_DAYS} day(s) in ${OUT_DIR}..."
    find "${OUT_DIR}" -maxdepth 1 -type f -name 'backup_*.tar.gz*' -mtime "+${BACKUP_RETENTION_DAYS}" -delete
  else
    echo "[BACKUP WARN] Ignoring invalid BACKUP_RETENTION_DAYS='${BACKUP_RETENTION_DAYS}' (expected positive integer)." >&2
  fi
fi
