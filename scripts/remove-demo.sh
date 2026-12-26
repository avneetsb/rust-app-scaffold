#!/usr/bin/env bash
set -euo pipefail

# Cleanly remove the throwaway "Scaffold Demo" microservice when starting a real project.
# Safe by default: runs in --dry-run mode unless --apply is explicitly passed.
# Uses explicit DEMO_BEGIN / DEMO_END markers so surrounding code is never corrupted.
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
  echo "[DRY-RUN] Would strip DEMO_BEGIN..DEMO_END blocks in:"
  echo "  - Cargo.toml"
  echo "  - compose.yaml"
  echo "  - compose.ghcr.yaml"
  echo "  - infra/ingress/Caddyfile"
  echo "  - infra/observability/prometheus/prometheus.yml"
  echo "  - infra/observability/prometheus/alerts.yml"
  echo "  - services/api-gateway/src/main.rs"
  echo "  - ui/src/App.tsx"
  echo "  - ui/src/lib/api.ts"
  echo "  - .github/workflows/ci.yml"
  echo "  - .github/workflows/release.yml"
  echo "  - .github/workflows/ghcr-cleanup.yml"
  echo "Run './scripts/remove-demo.sh --apply' to execute."
  exit 0
fi

strip_markers() {
  local file="$1"
  [[ -f "${file}" ]] || return 0
  local tmp
  tmp="$(mktemp)"
  awk '
    /DEMO_BEGIN/ { skip=1; next }
    /DEMO_END/ { skip=0; next }
    skip { next }
    { lines[++n] = $0 }
    END {
      while (n > 0 && lines[n] ~ /^[[:space:]]*$/) n--
      for (i = 1; i <= n; i++) print lines[i]
    }
  ' "${file}" > "${tmp}" && mv "${tmp}" "${file}"
}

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

for target in \
  compose.yaml \
  compose.ghcr.yaml \
  infra/ingress/Caddyfile \
  infra/observability/prometheus/prometheus.yml \
  infra/observability/prometheus/alerts.yml \
  services/api-gateway/src/main.rs \
  ui/src/App.tsx \
  ui/src/lib/api.ts \
  .github/workflows/release.yml \
  .github/workflows/ghcr-cleanup.yml; do
  strip_markers "${target}"
done

# Update OpenAPI snapshots & generated TS types if cargo is available
if command -v cargo >/dev/null 2>&1; then
  rm -f contracts/openapi/scaffold-demo.json ui/src/generated/scaffold-demo.d.ts
fi

echo "[OK] Removed Scaffold Demo and cleaned all marked references."
echo "Run 'cargo factory openapi-export && cargo factory codegen-ts && cargo factory verify --ui' to confirm."
