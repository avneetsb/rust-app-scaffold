#!/usr/bin/env bash
set -euo pipefail

# Zero-host-dependency Visual QA: captures desktop & mobile screenshots via official Playwright container.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/.snapshots/screenshots"
URL="${1:-http://host.docker.internal:8080/}"
mkdir -p "${OUT_DIR}"

docker run --rm --ipc=host -v "${OUT_DIR}:/out" mcr.microsoft.com/playwright:v1.50.0-noble \
  npx --yes playwright screenshot --viewport-size=1440,900 "${URL}" /out/desktop.png

docker run --rm --ipc=host -v "${OUT_DIR}:/out" mcr.microsoft.com/playwright:v1.50.0-noble \
  npx --yes playwright screenshot --viewport-size=390,844 "${URL}" /out/mobile.png

echo "[VISUAL QA OK] Screenshots saved to ${OUT_DIR}/{desktop,mobile}.png"
