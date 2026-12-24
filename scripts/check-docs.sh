#!/usr/bin/env bash
set -euo pipefail

# Enforces presence of the complete required documentation and template suite.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

REQUIRED_FILES=(
  "README.md"
  "CONTRIBUTING.md"
  "CHANGELOG.md"
  "CODE_OF_CONDUCT.md"
  "SECURITY.md"
  "AUTHORS.md"
  "LICENSE"
  "CITATION.cff"
  "docs/README.md"
  "docs/INSTALLATION.md"
  "docs/USER_GUIDE.md"
  "docs/USAGE.md"
  "docs/API.md"
  "docs/CONFIGURATION.md"
  "docs/TESTING.md"
  "docs/DEVELOPMENT.md"
  "docs/MIGRATION.md"
  "docs/TROUBLESHOOTING.md"
  "docs/STYLE_GUIDE.md"
  "docs/CODING_STANDARDS.md"
  "docs/GLOSSARY.md"
  "docs/EXTENDING.md"
  "docs/ADDING_NEW_FEATURES.md"
  "docs/ROADMAP.md"
  "docs/REFERENCES.md"
  "docs/TOOLS_AND_TECH_STACK.md"
  "docs/RELEASE_PROCESS.md"
  "docs/CI_CD_SETUP.md"
  "docs/GIT_WORKFLOW.md"
  "docs/OBSERVABILITY.md"
  "docs/SCAFFOLD_DEMO.md"
  "docs/SECURITY_AND_SECRETS.md"
  "docs/JOBS_AND_SCHEDULER.md"
  "docs/factory/SOFTWARE_FACTORY.md"
  "docs/factory/HEXAGONAL_ARCHITECTURE.md"
  "docs/context/PROJECT_CONTEXT.md"
  "docs/context/DECISION_LEDGER.md"
  "docs/context/PITFALLS_LEDGER.md"
  "docs/adr/README.md"
  "docs/rfc/README.md"
  "docs/spec/README.md"
  "docs/wiki/README.md"
  "docs/lifecycle/AGENTIC_LIFECYCLE.md"
  "docs/templates/PR_TEMPLATE.md"
  "docs/templates/ISSUE_TEMPLATE.md"
  "docs/templates/BEAD_TEMPLATE.md"
  "docs/templates/ADR_TEMPLATE.md"
  "docs/templates/RFC_TEMPLATE.md"
  "docs/templates/WIKI_TEMPLATE.md"
  "docs/templates/GENERAL_TEMPLATE.md"
  ".github/PULL_REQUEST_TEMPLATE.md"
  ".github/ISSUE_TEMPLATE/bug_report.md"
  ".github/ISSUE_TEMPLATE/feature_request.md"
)

MISSING=0
for f in "${REQUIRED_FILES[@]}"; do
  if [[ ! -s "${f}" ]]; then
    echo "[DOCS ERROR] Missing or empty required file: ${f}" >&2
    MISSING=1
  fi
done

if [[ "${MISSING}" -ne 0 ]]; then
  exit 1
fi
echo "[DOCS OK] All ${#REQUIRED_FILES[@]} required documentation and template files present."
