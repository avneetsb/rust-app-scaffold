# Release Process

Every release is reproducible, contract-checked, and backed up before tagging.

## Checklist

1. Ensure all Beads targeted for the release are closed and verified.
2. Run `make env-sync && cargo factory env-sync --check` and `make contracts`.
3. Run `make check` (`./scripts/check-all.sh`) and `cargo factory verify --json`.
4. Verify Docker Compose configs: `docker compose -f compose.yaml -f compose.dev.yaml -f compose.tools.yaml -f compose.llm.yaml config --quiet`.
5. Take a personal snapshot with `make backup` before deploying schema changes.
6. Update `CHANGELOG.md` and workspace version in `Cargo.toml`.
7. Commit and push an annotated SemVer tag (`vX.Y.Z`) to trigger `.github/workflows/release.yml`.
