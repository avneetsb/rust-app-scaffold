# Release Process

1. Ensure all Beads targeted for the release are closed and verified.
2. Run `make check` (`./scripts/check-all.sh`).
3. Update `CHANGELOG.md` and workspace version in `Cargo.toml`.
4. Commit and push an annotated SemVer tag (`vX.Y.Z`) to trigger `.github/workflows/release.yml`.
