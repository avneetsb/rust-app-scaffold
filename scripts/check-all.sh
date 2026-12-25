#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

./scripts/check-architecture.sh
./scripts/check-docs.sh
./scripts/check-docs-freshness.sh
./scripts/check-lifecycle.sh

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo factory env-sync --check
cargo factory check-migrations

if command -v cargo-deny >/dev/null 2>&1; then
  cargo deny check advisories bans licenses sources
else
  echo "[WARN] cargo-deny not installed in current shell; run via tools container for OSS license gate."
fi

echo "[ALL OK] All quality, architecture, docs, lifecycle, and test checks passed."
