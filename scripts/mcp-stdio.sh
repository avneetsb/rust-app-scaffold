#!/usr/bin/env bash
set -euo pipefail

# Container-first stdio MCP v2 launcher (pure JSON-RPC 2.0 on stdout; diagnostics on stderr only).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

if command -v cargo >/dev/null 2>&1; then
  exec cargo factory mcp
fi

echo "[mcp-stdio] host cargo not found; launching containerized tools MCP server..." >&2
exec docker compose -f compose.yaml -f compose.tools.yaml --profile tools \
  run --rm -T --no-deps tools cargo factory mcp
