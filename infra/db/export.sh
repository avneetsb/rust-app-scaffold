#!/usr/bin/env bash
set -euo pipefail

DB_USER="${POSTGRES_USER:-app}"
DB_NAME="${POSTGRES_DB:-appdb}"
OUT_DIR="${EXPORT_DIR:-/exports}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"

mkdir -p "${OUT_DIR}"

echo "Exporting CSV snapshots to ${OUT_DIR} (${STAMP})..."
TABLES="$(psql -U "${DB_USER}" -d "${DB_NAME}" -At -v ON_ERROR_STOP=1 -c \
  "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename <> 'seaql_migrations' AND tablename NOT IN (SELECT c.relname FROM pg_inherits i JOIN pg_class c ON c.oid = i.inhrelid) ORDER BY tablename;")"

while IFS= read -r tbl; do
  [[ -z "${tbl}" ]] && continue
  psql -U "${DB_USER}" -d "${DB_NAME}" -v ON_ERROR_STOP=1 -c \
    "\COPY (SELECT * FROM public.\"${tbl}\") TO '${OUT_DIR}/${tbl}_${STAMP}.csv' WITH CSV HEADER"
done <<< "${TABLES}"

MATVIEWS="$(psql -U "${DB_USER}" -d "${DB_NAME}" -At -v ON_ERROR_STOP=1 -c \
  "SELECT matviewname FROM pg_matviews WHERE schemaname = 'public' ORDER BY matviewname;")"

while IFS= read -r mv; do
  [[ -z "${mv}" ]] && continue
  psql -U "${DB_USER}" -d "${DB_NAME}" -v ON_ERROR_STOP=1 -c \
    "\COPY (SELECT * FROM public.\"${mv}\") TO '${OUT_DIR}/${mv}_${STAMP}.csv' WITH CSV HEADER"
done <<< "${MATVIEWS}"

echo "Creating compressed logical dump..."
pg_dump -U "${DB_USER}" -d "${DB_NAME}" -Fc -f "${OUT_DIR}/${DB_NAME}_${STAMP}.dump"

echo "Export completed: ${OUT_DIR}"
