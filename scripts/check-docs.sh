#!/usr/bin/env bash
set -euo pipefail

# Enforces presence, structural quality, link validity, and detailed Mermaid diagrams
# across the complete required documentation and template suite.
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
  "docs/ENGINEERING_GUIDELINES.md"
  "docs/factory/SOFTWARE_FACTORY.md"
  "docs/factory/HEXAGONAL_ARCHITECTURE.md"
  "docs/context/PROJECT_CONTEXT.md"
  "docs/context/DECISION_LEDGER.md"
  "docs/context/PITFALLS_LEDGER.md"
  "docs/adr/README.md"
  "docs/rfc/README.md"
  "docs/spec/README.md"
  "docs/wiki/README.md"
  "docs/wiki/architecture-overview.md"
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
  if [[ "${f}" == "docs/SCAFFOLD_DEMO.md" && ! -d "services/scaffold-demo" ]]; then
    continue
  fi
  if [[ ! -s "${f}" ]]; then
    echo "[DOCS ERROR] Missing or empty required file: ${f}" >&2
    MISSING=1
  fi
done

if [[ "${MISSING}" -ne 0 ]]; then
  exit 1
fi

python3 - <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(".").resolve()

# Files that must contain at least one detailed Mermaid diagram (valid header + >= 4 body lines)
MERMAID_REQUIRED = [
    "README.md",
    "docs/wiki/architecture-overview.md",
    "docs/factory/HEXAGONAL_ARCHITECTURE.md",
    "docs/factory/SOFTWARE_FACTORY.md",
    "docs/lifecycle/AGENTIC_LIFECYCLE.md",
    "docs/API.md",
    "docs/CONFIGURATION.md",
    "docs/OBSERVABILITY.md",
    "docs/PRODUCTION_OPS.md",
    "docs/FACTORY_STUDIO.md",
    "docs/POWER_USER_TOOLKIT.md",
    "docs/JOBS_AND_SCHEDULER.md",
    "docs/SECURITY_AND_SECRETS.md",
    "docs/MIGRATION.md",
    "docs/CI_CD_SETUP.md",
    "docs/TESTING.md",
    "docs/ENGINEERING_GUIDELINES.md",
]

VALID_MERMAID_PREFIXES = (
    "flowchart ",
    "flowchart\n",
    "graph ",
    "graph\n",
    "sequenceDiagram",
    "stateDiagram-v2",
    "stateDiagram",
    "classDiagram",
    "erDiagram",
    "xychart-beta",
)

# Collect all markdown files to validate structure & links
md_files = [
    root / "README.md",
    root / "CONTRIBUTING.md",
    root / "SECURITY.md",
    root / "AGENTS.md",
    root / "CLAUDE.md",
]
md_files.extend(sorted((root / "docs").rglob("*.md")))

link_re = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
errors = []

for path in md_files:
    rel = path.relative_to(root).as_posix()
    if not path.is_file():
        errors.append(f"{rel}: missing file")
        continue
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()

    is_wiki_partial = rel in {"docs/wiki/_Sidebar.md", "docs/wiki/_Footer.md"}
    if not is_wiki_partial:
        if not any(line.startswith("# ") for line in lines):
            errors.append(f"{rel}: missing top-level '# ' H1 heading")
        if not any(line.startswith("## ") for line in lines):
            errors.append(f"{rel}: missing at least one '## ' H2 section heading")

    # Track code fences and validate mermaid blocks
    in_fence = False
    fence_char = ""
    fence_len = 0
    fence_lang = ""
    block_lines = []
    mermaid_valid_count = 0

    for idx, line in enumerate(lines, start=1):
        stripped = line.lstrip()
        m_open = re.match(r"^(`{3,}|~{3,})(.*)$", stripped)
        if not in_fence:
            if m_open:
                in_fence = True
                fence_char = m_open.group(1)[0]
                fence_len = len(m_open.group(1))
                fence_lang = m_open.group(2).strip().split()[0] if m_open.group(2).strip() else ""
                block_lines = []
                continue

            # Only check markdown links outside fenced code blocks
            line_no_code = re.sub(r"`[^`]*`", "", line)
            for target in link_re.findall(line_no_code):
                target = target.strip().split()[0]
                if not target or target.startswith(("#", "http://", "https://", "mailto:", "file://", "data:")):
                    continue
                target_path = target.split("#", 1)[0]
                if not target_path:
                    continue
                # Skip template placeholder links
                if "<" in target_path or ">" in target_path or "{" in target_path or "YYYY" in target_path:
                    continue
                resolved = (path.parent / target_path).resolve()
                if not resolved.exists():
                    errors.append(f"{rel}:{idx}: broken relative link '{target}'")
        else:
            close_pat = rf"^{re.escape(fence_char)}{{{fence_len},}}\s*$"
            if re.match(close_pat, stripped):
                if fence_lang == "mermaid":
                    non_empty = [b.strip() for b in block_lines if b.strip() and not b.strip().startswith("%%")]
                    if not non_empty:
                        errors.append(f"{rel}:{idx}: empty mermaid code block")
                    else:
                        header = non_empty[0]
                        if not any(header == p.strip() or header.startswith(p) for p in VALID_MERMAID_PREFIXES):
                            errors.append(f"{rel}:{idx}: unsupported/invalid mermaid diagram header '{header}'")
                        elif len(non_empty) - 1 < 4:
                            errors.append(
                                f"{rel}:{idx}: mermaid diagram '{header}' must have >= 4 body lines (got {len(non_empty) - 1})"
                            )
                        else:
                            mermaid_valid_count += 1
                in_fence = False
                fence_lang = ""
                block_lines = []
            else:
                block_lines.append(line)

    if in_fence:
        errors.append(f"{rel}: unbalanced code fence (unclosed {fence_char * fence_len})")

    if rel in MERMAID_REQUIRED and mermaid_valid_count < 1:
        errors.append(f"{rel}: required detailed Mermaid diagram missing")

if errors:
    for e in errors:
        print(f"[DOCS ERROR] {e}", file=sys.stderr)
    sys.exit(1)

print(
    f"[DOCS OK] Verified {len(md_files)} Markdown files (structure, fences, links) "
    f"and detailed Mermaid diagrams across {len(MERMAID_REQUIRED)} core docs."
)
PY
echo "[DOCS OK] All ${#REQUIRED_FILES[@]} required documentation and template files present."
