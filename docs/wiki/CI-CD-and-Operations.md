# CI/CD & Operations

All GitHub Actions workflows mirror local `make check` / `cargo factory verify` gates and protect `main` and `refs/tags/v*` with strict zero-bypass rulesets.

## Workflows Summary

| Workflow | Purpose |
|----------|---------|
| **`ci.yml`** | `checks` (arch, docs, freshness, lifecycle, Compose configs, fmt, clippy, 30 `arch-tests`, benches, `env-sync`, `check-migrations`, OpenAPI drift, `remove-demo` smoke, `cargo-deny`), `lint-infra` (`shellcheck`, `yamllint`, `hadolint`), `ui-build`, 6-service Buildx GHA-cached `docker-build` (`@v4`/`@v7`), and single **`CI Gate`** aggregator. |
| **`security.yml`** | `cargo-deny` (`all-features`), `--all-features --locked` build, UI `npm audit`, Trivy filesystem/IaC scan (`v0.36.0`) + SARIF upload (`upload-sarif@v4`), and secret/Docker hardening checks. |
| **`pr-hygiene.yml`** | Conventional Commit PR titles, secret-file blocking, and protected guardrail enforcement (`dependabot[bot]`, `allow-guardrail-change` label, or owner `Guardrail-Change:` justification). |
| **`pr-automerge.yml`** | Enforces `infra/github/automerge-policy.json`: blocks fork/draft/`do-not-merge`/`hold`/`wip` PRs; enables squash auto-merge for owner `auto-merge`-labeled or non-major `dependabot[bot]` PRs. |
| **`repo-bootstrap.yml`** | Syncs labels automatically on `infra/github/**` edits and applies full repo settings/rulesets when `REPO_ADMIN_TOKEN` is set (portable across forks/template repos). |
| **`release.yml`** | On `v*` tag or `release: published`: enforces `CHANGELOG.md` + `docs/templates/RELEASE_NOTES_TEMPLATE.md` + `.github/release.yml`, publishes/updates all 8 native multi-arch GHCR images (`amd64`/`arm64`, dynamic `OCI_SOURCE`, SPDX SBOM, SLSA provenance, keyless Cosign), and populates the GitHub Release with exact manifest digests. |
| **`ghcr-cleanup.yml`** | Monthly pruning of old untagged GHCR manifests (`snok/container-retention-policy@v3.1.0`, keep 5, >30 days). |
| **`wiki-sync.yml`** | Automatically publishes `docs/wiki/*.md` (excluding `README.md`) to this live GitHub Wiki on pushes to `main`. |

## Day-2 Solo Operations

- `make up-ghcr` — Zero-compile start from signed GHCR packages
- `make deploy-solo ARGS='--prod --pull --version v1.0.0'` — Pre-deploy snapshot, `:rollback` image tags, migration, health gate & auto-rollback
- `make restore-drill` — Verify latest backup restores cleanly in ephemeral `tmpfs` Postgres
- `make cut-release VERSION=1.0.0` — Bump `Cargo.toml`, `ui/package.json`, and `CHANGELOG.md`
- `make new-app-instance ARGS='--name app2 --dest ../app2'` — Clone an isolated personal app instance
- `make justfile` parity — All targets are mirrored in both `Makefile` and `justfile` (enforced by `crates/arch-tests`).
