#!/usr/bin/env bash
set -euo pipefail

# Verifies that the agentic lifecycle spec and atomic bead template contain all required sections.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

STAGES=(
  intake prd rfc analyse spec research formulate architect structure prototype
  design refine build test verify benchmark integrate validate close
)
FAIL=0

for stage in "${STAGES[@]}"; do
  if ! grep -iq "${stage}" docs/lifecycle/AGENTIC_LIFECYCLE.md; then
    echo "[LIFECYCLE ERROR] Missing lifecycle stage in docs/lifecycle/AGENTIC_LIFECYCLE.md: ${stage}" >&2
    FAIL=1
  fi
done

FIELDS=(
  "Objective" "Description" "Context" "Priority" "Dependencies"
  "Predecessors" "Impediments" "Status" "Activity Log" "Decisions" "Definition of Done"
)
for field in "${FIELDS[@]}"; do
  if ! grep -iq "${field}" docs/templates/BEAD_TEMPLATE.md; then
    echo "[LIFECYCLE ERROR] Missing required bead field in docs/templates/BEAD_TEMPLATE.md: ${field}" >&2
    FAIL=1
  fi
done

if [[ "${FAIL}" -ne 0 ]]; then
  exit 1
fi
echo "[LIFECYCLE OK] All 18 lifecycle stages and mandatory bead fields verified."
