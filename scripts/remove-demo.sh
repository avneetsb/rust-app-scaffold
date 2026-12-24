#!/usr/bin/env bash
set -euo pipefail

# Cleanly remove the throwaway "Scaffold Demo" microservice when starting a real project.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

echo "Removing throwaway Scaffold Demo service..."
rm -rf services/scaffold-demo
rm -f ui/src/components/ScaffoldDemoView.tsx

echo "[OK] Removed services/scaffold-demo and UI demo view."
echo "Next manual cleanup (takes ~30s):"
echo "  1. Remove \"services/scaffold-demo\" from Cargo.toml [workspace.members]"
echo "  2. Remove the scaffold-demo service block from compose.yaml and Caddyfile (/demo/*)"
echo "  3. Remove the scaffold-demo scrape job from infra/observability/prometheus/prometheus.yml"
echo "  4. Remove the Scaffold Demo tab import from ui/src/App.tsx"
echo "  5. Run ./scripts/check-all.sh"
