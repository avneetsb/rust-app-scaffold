# CI/CD & Operations

All GitHub Actions workflows mirror local `make check` / `cargo factory verify` gates and protect `main` and `refs/tags/v*` with strict zero-bypass rulesets.

## Workflows Summary

| Workflow | Purpose |
|----------|---------|
| **`ci.yml`** | `checks` (arch, docs, freshness, lifecycle, Compose configs, fmt, clippy, 30 `arch-tests`, benches, `env-sync`, `check-migrations`, OpenAPI drift, `remove-demo` smoke, `cargo-deny`), `lint-infra` (`shellcheck`, `yamllint`, `hadolint`), `ui-build`, 6-service Buildx GHA-cached `docker-build` (`@v4`/`@v7`), and single **`CI Gate`** aggregator. |
| **`security.yml`** | `cargo-deny` (`all-features`), `--all-features --locked` build, UI `npm audit`, Trivy filesystem/IaC scan (`v0.36.0`) + SARIF upload (`upload-sarif@v4`), and secret/Docker hardening checks. |
| **`pr-hygiene.yml`** | Conventional Commit PR titles, secret-file blocking, and protected guardrail enforcement (`dependabot[bot]`, `allow-guardrail-change` label, or owner `Guardrail-Change:` justification). |
| **`release.yml`** | On `v*` tag: verifies full gates, publishes 8 multi-arch (`amd64`/`arm64`) GHCR images with SPDX SBOM, SLSA provenance & keyless Cosign signatures, and creates GitHub Releases with OpenAPI contract archives + `SHA256SUMS.txt`. |
| **`ghcr-cleanup.yml`** | Monthly pruning of old untagged GHCR manifests (`snok/container-retention-policy@v3.1.0`, keep 5, >30 days). |
| **`wiki-sync.yml`** | Automatically publishes `docs/wiki/*.md` (excluding `README.md`) to this live GitHub Wiki on pushes to `main`. |

## Day-2 Solo Operations

- `make up-ghcr` — Zero-compile start from signed GHCR packages
- `make deploy-solo ARGS='--prod --pull --version v1.0.0'` — Pre-deploy snapshot, `:rollback` image tags, migration, health gate & auto-rollback
- `make restore-drill` — Verify latest backup restores cleanly in ephemeral `tmpfs` Postgres
- `make cut-release VERSION=1.0.0` — Bump `Cargo.toml`, `ui/package.json`, and `CHANGELOG.md`
- `make new-app-instance ARGS='--name app2 --dest ../app2'` — Clone an isolated personal app instance
- `make justfile` parity — All targets are mirrored in both `Makefile` and `justfile` (enforced by `crates/arch-tests`).
