#!/usr/bin/env bash
set -euo pipefail

DB_USER="${POSTGRES_USER:-app}"
DB_NAME="${POSTGRES_DB:-appdb}"
OUT_DIR="${EXPORT_DIR:-/exports}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"

mkdir -p "${OUT_DIR}"

echo "Exporting CSV snapshots to ${OUT_DIR} (${STAMP})..."
psql -U "${DB_USER}" -d "${DB_NAME}" -v ON_ERROR_STOP=1 -c \
  "\COPY (SELECT * FROM public.items) TO '${OUT_DIR}/items_${STAMP}.csv' WITH CSV HEADER"
psql -U "${DB_USER}" -d "${DB_NAME}" -v ON_ERROR_STOP=1 -c \
  "\COPY (SELECT * FROM public.telemetry_events) TO '${OUT_DIR}/telemetry_events_${STAMP}.csv' WITH CSV HEADER"
psql -U "${DB_USER}" -d "${DB_NAME}" -v ON_ERROR_STOP=1 -c \
  "\COPY (SELECT * FROM public.telemetry_hourly_summary) TO '${OUT_DIR}/telemetry_hourly_summary_${STAMP}.csv' WITH CSV HEADER"

echo "Creating compressed logical dump..."
pg_dump -U "${DB_USER}" -d "${DB_NAME}" -Fc -f "${OUT_DIR}/${DB_NAME}_${STAMP}.dump"

echo "Export completed: ${OUT_DIR}"
