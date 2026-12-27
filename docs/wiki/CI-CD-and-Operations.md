# CI/CD & Operations

All GitHub Actions workflows mirror local `make check` / `cargo factory verify` gates and protect `main` and `refs/tags/v*` with strict zero-bypass rulesets.

## Workflows Summary

| Workflow | Purpose |
|----------|---------|
| **`ci.yml`** | `checks` (arch, docs, freshness, lifecycle, Compose configs incl. `compose.backup.yaml`, fmt, clippy, **32 `arch-tests`**, benches, `env-sync`, `check-migrations`, OpenAPI drift, `remove-demo` smoke incl. `compose.ghcr.yaml` & `rollback.yml`, `cargo-deny`), `lint-infra` (`shellcheck`, `yamllint`, `hadolint`), `ui-build` (incl. **Vitest `npm test`**), 7-image Buildx GHA-cached `docker-build` (incl. `db`), and single **`CI Gate`** aggregator. |
| **`security.yml`** | `cargo-deny` (`all-features`), `--all-features --locked` build, UI `npm audit`, **blocking Trivy filesystem/IaC scan (`exit-code: "1"`, `v0.36.0`)** + SARIF upload (`upload-sarif@v4`), and secret/Docker/OpenBao Raft+TLS hardening checks. |
| **`pr-hygiene.yml`** | Conventional Commit PR titles, secret-file blocking, and protected guardrail enforcement (`dependabot[bot]`, `allow-guardrail-change` label, or owner `Guardrail-Change:` justification). |
| **`pr-automerge.yml`** | Enforces `infra/github/automerge-policy.json` (single source of truth for `protected_guardrail_globs` via `fnmatch`): blocks fork/draft/`do-not-merge`/`hold`/`wip` PRs; enables squash auto-merge for owner `auto-merge`-labeled or non-major `dependabot[bot]` PRs. |
| **`repo-bootstrap.yml`** | Syncs labels automatically on `infra/github/**` edits and applies full repo settings/CodeQL default setup/rulesets (incl. native **`code_scanning` CodeQL rule**) when `REPO_ADMIN_TOKEN` is set. |
| **`release.yml`** | Uses Node 24 artifact actions (`upload-artifact@v7`, `download-artifact@v8`); on `v*` tag or `release: published`: enforces `CHANGELOG.md` + `docs/templates/RELEASE_NOTES_TEMPLATE.md` + `.github/release.yml`, runs **blocking Trivy image scans (`CRITICAL,HIGH`, `ignore-unfixed: true`)** before attestation & signing, publishes/updates all **9 native multi-arch GHCR images** (8 after `remove-demo.sh`), and populates the GitHub Release with exact manifest digests. |
| **`rollback.yml`** | Manual `workflow_dispatch` (requires `ROLLBACK` confirmation) to re-tag `:latest` back to a verified `vX.Y.Z` digest across all published images. |
| **`ghcr-cleanup.yml`** | Dynamically detects `personal` vs `organization` account type and prunes old untagged GHCR manifests (`snok/container-retention-policy@v3.1.0`, keep 5, >30 days). |
| **`wiki-sync.yml`** | Automatically publishes `docs/wiki/*.md` (excluding `README.md`) to this live GitHub Wiki on pushes to `main`. |

## Day-2 Solo Operations

- `make up-ghcr` — Zero-compile start from signed GHCR packages
- `make deploy-solo ARGS='--prod --pull --verify-signatures --version v1.2.0'` — Pre-deploy backup, Cosign verify, `:rollback` tags, migration, health gate & auto-rollback
- `make doctor-prod` — Zero-secret-leak production readiness audit
- `make restore-drill` — Verify latest backup restores cleanly in ephemeral `tmpfs` Postgres
- `make cut-release VERSION=1.2.0` — Bump `Cargo.toml`, `ui/package.json`, and `CHANGELOG.md`
- `make new-app-instance ARGS='--name app2 --dest ../app2'` — Clone an isolated personal app instance
- `make justfile` parity — All targets are mirrored in both `Makefile` and `justfile` (enforced by `crates/arch-tests`).
