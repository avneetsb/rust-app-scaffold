#!/usr/bin/env bash
set -euo pipefail

# Generates a compact, always-current codebase snapshot at .context/repo-snapshot.md
# so AI agents always start with accurate structural & historical context.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

mkdir -p .context
OUT=".context/repo-snapshot.md"

{
  echo "# Auto-Generated Repository Snapshot"
  echo ""
  echo "- Generated at (UTC): $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "- Branch: $(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)"
  echo "- Commit: $(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
  echo ""
  echo "## Crates"
  for d in crates/*; do [[ -d "$d" ]] && echo "- \`$d\`"; done
  echo ""
  echo "## Services"
  for d in services/*; do [[ -d "$d" ]] && echo "- \`$d\`"; done
  echo ""
  echo "## Migrations"
  for f in crates/app-migrations/src/m*.rs; do [[ -f "$f" ]] && echo "- \`$f\`"; done
  echo ""
  echo "## OpenAPI Routes"
  grep -rnE 'path = "/api/' services/*/src/main.rs 2>/dev/null | sed 's/^/- /' || true
  echo ""
  echo "## Prometheus Scrape Jobs"
  grep -E '^\s*-\s*job_name:' infra/observability/prometheus/prometheus.yml 2>/dev/null | sed 's/^\s*/- /' || true
  echo ""
  echo "## Recent Commits"
  git log -n 10 --oneline 2>/dev/null | sed 's/^/- /' || echo "- (no git history)"
} > "${OUT}"

echo "[CONTEXT OK] Wrote ${OUT}"
