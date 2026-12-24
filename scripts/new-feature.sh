#!/usr/bin/env bash
set -euo pipefail

# Plain-English Software Factory intake helper for technical and non-technical builders.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

TITLE="${1:-}"
TIER="standard"
shift || true

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tier) TIER="${2:-standard}"; shift 2 ;;
    *) shift ;;
  esac
done

if [[ -z "${TITLE}" ]]; then
  echo "Usage: ./scripts/new-feature.sh \"Plain-English feature description\" [--tier fast|standard|architectural]" >&2
  exit 1
fi

./scripts/refresh-context.sh >/dev/null
cat <<EOF
Software Factory Intake Ready
  Feature : ${TITLE}
  Tier    : ${TIER}
  Context : .context/repo-snapshot.md, docs/context/PROJECT_CONTEXT.md, docs/context/DECISION_LEDGER.md

Recommended Agent Prompt (copy/paste into Pi, Codex, Claude Code, Antigravity, or Copilot):
  "Read AGENTS.md, docs/context/PROJECT_CONTEXT.md, docs/context/DECISION_LEDGER.md, and
   .context/repo-snapshot.md. Implement '${TITLE}' using the ${TIER} track in
   docs/factory/SOFTWARE_FACTORY.md. Follow hexagonal architecture (crates/* ports/adapters
   first), check CodeGraph for reuse, enforce app-pools & observe_router, track work in Beads,
   run ./scripts/check-all.sh, and report exact test evidence."
EOF
