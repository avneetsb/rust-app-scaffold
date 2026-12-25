#!/usr/bin/env bash
set -euo pipefail

# Backward-compatible wrapper delegating to the full portable GitHub repository bootstrapper.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec "${ROOT_DIR}/scripts/bootstrap-github-repo.sh" "$@"
