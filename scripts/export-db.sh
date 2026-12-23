#!/usr/bin/env bash
set -euo pipefail

docker compose exec -T db export-db
