# CI/CD Setup & Supply-Chain Pipeline

GitHub Actions workflows live in `.github/workflows/` and enforce strict parity with local gates, zero-bypass branch protection, Trivy SARIF scanning, and signed multi-arch GHCR releases.

## CI/CD & Release Topology

```mermaid
flowchart LR
  PR["PR / Push -> main"] --> Checks["checks (Rust 1.100.1 + Policy + arch-tests)"]
  PR --> Lint["lint-infra (ShellCheck + yamllint + Hadolint)"]
  PR --> UI["ui-build (Node 22 + Vite + Image)"]
  PR --> Hygiene["PR Hygiene & Guardrail Check (pr-hygiene.yml)"]
  PR --> Sec["Dependency, Secret & Posture Audit (security.yml + blocking Trivy SARIF)"]
  PR --> CodeQL["CodeQL Code Scanning (code_scanning rule)"]
  Checks --> Matrix["docker-build (6 Buildx GHA-cached images)"]
  Lint --> Matrix
  UI --> Matrix
  Matrix --> Gate["CI Gate (Single Required Aggregator)"]
  Gate --> Merge["Squash Merge to protected main"]
  Sec --> Merge
  CodeQL --> Merge
  Hygiene --> Merge
  Merge --> Wiki["wiki-sync.yml -> GitHub Wiki"]
  Merge --> Tag["Immutable Tag vX.Y.Z"]
  Tag --> Release["release.yml (9 Multi-Arch GHCR + SBOM + SLSA + Cosign + GitHub Release)"]
```

## Workflows

| Workflow | Trigger | Purpose |
|----------|---------|---------|
| **`ci.yml`** | Push / PR to `main` | Runs `checks` (arch, docs, freshness, lifecycle, Compose configs incl. `compose.backup.yaml` & `compose.ghcr.yaml`, fmt, clippy, `arch-tests`, benches, `env-sync --check`, `check-migrations`, OpenAPI drift, `remove-demo.sh --apply` smoke incl. `compose.ghcr.yaml`, `cargo-deny`), `lint-infra` (`shellcheck`, `yamllint`, `hadolint`), `ui-build` (`typecheck`, `lint`, Vitest `npm test`, `build`, image), 7-image Buildx GHA-cached `docker-build` (incl. `db`), and the single **`CI Gate`** aggregator. |
| **`security.yml`** | Push / PR / weekly cron | `cargo-deny`, `cargo check --workspace --all-features --locked`, UI `npm audit --omit=dev --audit-level=high`, **blocking Trivy filesystem/IaC scan** (`exit-code: "1"`, `aquasecurity/trivy-action@v0.36.0`) uploading SARIF via `github/codeql-action/upload-sarif@v4`, and secret/Docker/OpenBao Raft+TLS hardening checks. |
| **`pr-hygiene.yml`** | PR events on `main` | Enforces Conventional Commit PR titles, blocks `.env`/private keys, and gates protected guardrail files behind `dependabot[bot]`, label `allow-guardrail-change`, or repo owner `Guardrail-Change: <reason>`. |
| **`pr-automerge.yml`** | PR events on `main` | Evaluates `infra/github/automerge-policy.json` (single source of truth for `protected_guardrail_globs` via `fnmatch`); refuses fork/draft/blocked (`do-not-merge`, `hold`, `wip`) PRs and enables squash auto-merge with branch deletion for owner PRs labeled `auto-merge` or non-major `dependabot[bot]` PRs. |
| **`repo-bootstrap.yml`** | Push to `main` (`infra/github/**`) / manual | Syncs labels via `GITHUB_TOKEN` and full settings/security/CodeQL default setup/rulesets via `REPO_ADMIN_TOKEN` (or prints 1-command local bootstrap instructions in job summary for forks/templates). |
| **`release.yml`** | Tag `v*` / `release: published` / manual | Uses Node 24 artifact actions (`upload-artifact@v7`, `download-artifact@v8`), enforces `CHANGELOG.md` + `docs/templates/RELEASE_NOTES_TEMPLATE.md` + `.github/release.yml`, builds & pushes **9 native multi-arch (`linux/amd64` + `linux/arm64`) images** (incl. `scaffold-demo` inside `DEMO` markers) to `ghcr.io` with dynamic `OCI_SOURCE`, runs **blocking Trivy image scans** (`CRITICAL,HIGH`, `ignore-unfixed: true`) before attestation & signing, attaches SPDX SBOM, SLSA provenance, keyless Cosign signatures, and creates/updates the templated GitHub Release with exact manifest digests. |
| **`rollback.yml`** | Manual (`workflow_dispatch`) | Verifies an existing `vX.Y.Z` tag across all GHCR images (honoring `DEMO` markers) and re-tags `:latest` back to that digest (requires typing `ROLLBACK`). |
| **`ghcr-cleanup.yml`** | Monthly cron / manual | Dynamically detects `personal` vs `organization` account type and prunes untagged GHCR manifests older than 30 days while keeping the 5 most recent (`snok/container-retention-policy@v3.1.0`). |
| **`wiki-sync.yml`** | Push to `main` (`docs/wiki/**`) | Mirrors `docs/wiki/*.md` (excluding `README.md`) to the live GitHub Wiki automatically. |
| **`.github/dependabot.yml`** | Weekly | Grouped minor/patch updates for Cargo, npm (`/ui`), Docker, and GitHub Actions. |

## Strict GitHub Rulesets

Rulesets are version-controlled under `infra/github/` and applied via `./scripts/apply-branch-protection.sh`:

- **`main-strict-pr-only` (`infra/github/main-ruleset.json`):** zero bypass (`bypass_actors: []`), squash-only linear history, deletion & non-fast-forward blocked, required thread resolution, strict status checks (**`CI Gate`**, **`Dependency, Secret & Posture Audit`**, **`PR Hygiene & Guardrail Check`**), and native **`code_scanning`** rule blocking PRs on **CodeQL** `high_or_higher` security alerts or `errors`.
- **`immutable-release-tags` (`infra/github/tag-ruleset.json`):** blocks deletion and force-update on `refs/tags/v*`.

See [GIT_WORKFLOW.md](GIT_WORKFLOW.md) and [RELEASE_PROCESS.md](RELEASE_PROCESS.md) for day-to-day commands.

## Local Parity

```bash
make install-hooks                              # Enable .githooks/pre-commit + .githooks/pre-push
make bootstrap-github                           # Apply ALL repo settings, labels, topics, security & rulesets
make check                                      # Arch, docs, freshness, lifecycle, fmt, clippy, test, env-sync, check-migrations, deny
make contracts                                  # Regenerate OpenAPI JSON + TS DTOs
./scripts/bootstrap-github-repo.sh --dry-run    # Preview portable Repo-as-Code GitHub settings
```
