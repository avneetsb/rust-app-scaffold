#!/usr/bin/env bash
set -euo pipefail

# 1-Click Personal Backup: dumps PostgreSQL + metadata into a compressed archive under ./backups/.
# Optional AES-256 encryption when BACKUP_PASSPHRASE is set.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_DIR="${ROOT_DIR}/backups"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

mkdir -p "${OUT_DIR}"
echo "Creating personal backup snapshot (${STAMP})..."
docker compose exec -T db pg_dump -U "${POSTGRES_USER:-app}" -Fc "${POSTGRES_DB:-appdb}" > "${WORK_DIR}/appdb.dump"
cp -f .env.example "${WORK_DIR}/env.example"
echo "timestamp=${STAMP}" > "${WORK_DIR}/manifest.txt"

ARCHIVE="${OUT_DIR}/backup_${STAMP}.tar.gz"
tar -czf "${ARCHIVE}" -C "${WORK_DIR}" .

if [[ -n "${BACKUP_PASSPHRASE:-}" ]]; then
  openssl enc -aes-256-cbc -pbkdf2 -salt -in "${ARCHIVE}" -out "${ARCHIVE}.enc" -pass env:BACKUP_PASSPHRASE
  rm -f "${ARCHIVE}"
  echo "[BACKUP OK] Encrypted backup written to ${ARCHIVE}.enc"
else
  echo "[BACKUP OK] Backup written to ${ARCHIVE}"
fi
