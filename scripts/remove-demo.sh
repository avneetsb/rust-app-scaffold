#!/usr/bin/env bash
set -euo pipefail

# Cleanly remove the throwaway "Scaffold Demo" microservice when starting a real project.
# Safe by default: runs in --dry-run mode unless --apply is explicitly passed.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

APPLY=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --apply) APPLY=1; shift ;;
    --dry-run) APPLY=0; shift ;;
    -h|--help)
      echo "Usage: ./scripts/remove-demo.sh [--dry-run | --apply]"
      exit 0
      ;;
    *) echo "[ERROR] Unknown option: $1" >&2; exit 1 ;;
  esac
done

PATHS_TO_DELETE=(
  "services/scaffold-demo"
  "ui/src/components/ScaffoldDemoView.tsx"
  "contracts/openapi/scaffold-demo.json"
  "ui/src/generated/scaffold-demo.d.ts"
)

if [[ "${APPLY}" -eq 0 ]]; then
  echo "[DRY-RUN] Would remove the following paths:"
  for p in "${PATHS_TO_DELETE[@]}"; do
    [[ -e "${p}" ]] && echo "  - ${p}"
  done
  echo "[DRY-RUN] Would clean references in:"
  echo "  - Cargo.toml"
  echo "  - compose.yaml (scaffold-demo service & ingress.depends_on)"
  echo "  - infra/ingress/Caddyfile (/demo/* & /openapi/demo.json)"
  echo "  - infra/observability/prometheus/prometheus.yml (job_name: scaffold-demo)"
  echo "  - ui/src/App.tsx (Scaffold Demo tab & import)"
  echo "  - ui/src/lib/api.ts (demo helper methods)"
  echo "  - .github/workflows/ci.yml (docker-build matrix)"
  echo "Run './scripts/remove-demo.sh --apply' to execute."
  exit 0
fi

for p in "${PATHS_TO_DELETE[@]}"; do
  rm -rf "${p}"
done

# Strip workspace member from Cargo.toml
tmp="$(mktemp)"
grep -v '"services/scaffold-demo",' Cargo.toml > "${tmp}" && mv "${tmp}" Cargo.toml

# Strip scaffold-demo from CI matrix
if [[ -f .github/workflows/ci.yml ]]; then
  sed -i.bak 's/, scaffold-demo//' .github/workflows/ci.yml && rm -f .github/workflows/ci.yml.bak
fi

# Strip scaffold-demo dependency & service block from compose.yaml
awk '
  /^  # THROWAWAY End-to-End Microservice/ { skip=1; next }
  skip && /^  # / { skip=0 }
  /^      scaffold-demo:/ { skip_dep=1; next }
  skip_dep && /^        condition:/ { skip_dep=0; next }
  !skip { print }
' compose.yaml > "${tmp}" && mv "${tmp}" compose.yaml

# Strip /demo/* and /openapi/demo.json blocks from Caddyfile
awk '
  /handle \/demo\/\*/ || /handle \/openapi\/demo\.json/ { skip=1; depth=1; next }
  skip {
    for (i=1; i<=length($0); i++) {
      c = substr($0, i, 1)
      if (c == "{") depth++
      else if (c == "}") depth--
    }
    if (depth <= 0) skip=0
    next
  }
  { print }
' infra/ingress/Caddyfile > "${tmp}" && mv "${tmp}" infra/ingress/Caddyfile

# Strip scaffold-demo scrape job from prometheus.yml
awk '
  /^  - job_name: scaffold-demo/ { skip=1; next }
  skip && /^  - job_name:/ { skip=0 }
  !skip { print }
' infra/observability/prometheus/prometheus.yml > "${tmp}" && mv "${tmp}" infra/observability/prometheus/prometheus.yml

# Strip demo tab & import from ui/src/App.tsx
awk '
  /ScaffoldDemoView/ { next }
  /TabsTrigger value="demo"/ { skip=3; next }
  /TabsContent value="demo"/ { skip=3; next }
  skip > 0 { skip--; next }
  { print }
' ui/src/App.tsx > "${tmp}" && mv "${tmp}" ui/src/App.tsx

# Strip demo methods from ui/src/lib/api.ts (keep non-demo methods)
awk '
  /DEMO_BEGIN/ { skip=1; next }
  /DEMO_END/ { skip=0; next }
  !skip { print }
' ui/src/lib/api.ts > "${tmp}" && mv "${tmp}" ui/src/lib/api.ts

echo "[OK] Removed Scaffold Demo and cleaned all references."
echo "Run 'cargo factory verify --ui' to confirm the workspace stays green."
