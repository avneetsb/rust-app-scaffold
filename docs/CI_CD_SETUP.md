# CI/CD Setup & Supply-Chain Pipeline

GitHub Actions workflows live in `.github/workflows/` and enforce strict parity with local gates, zero-bypass branch protection, Trivy SARIF scanning, and signed multi-arch GHCR releases.

## CI/CD & Release Topology

```mermaid
flowchart LR
  PR["PR / Push -> main"] --> Checks["checks (Rust 1.100.1 + Policy + arch-tests)"]
  PR --> Lint["lint-infra (ShellCheck + yamllint + Hadolint)"]
  PR --> UI["ui-build (Node 22 + Vite + Image)"]
  PR --> Hygiene["PR Hygiene & Guardrail Check (pr-hygiene.yml)"]
  PR --> Sec["Dependency, Secret & Posture Audit (security.yml + Trivy SARIF)"]
  Checks --> Matrix["docker-build (6 Buildx GHA-cached images)"]
  Lint --> Matrix
  UI --> Matrix
  Matrix --> Gate["CI Gate (Single Required Aggregator)"]
  Gate --> Merge["Squash Merge to protected main"]
  Sec --> Merge
  Hygiene --> Merge
  Merge --> Wiki["wiki-sync.yml -> GitHub Wiki"]
  Merge --> Tag["Immutable Tag vX.Y.Z"]
  Tag --> Release["release.yml (8 Multi-Arch GHCR + SBOM + SLSA + Cosign + GitHub Release)"]
```

## Workflows

| Workflow | Trigger | Purpose |
|----------|---------|---------|
| **`ci.yml`** | Push / PR to `main` | Runs `checks` (arch, docs, freshness, lifecycle, Compose configs incl. `compose.ghcr.yaml`, fmt, clippy, 30 `arch-tests`, benches, `env-sync --check`, `check-migrations`, OpenAPI drift, `remove-demo.sh --apply` smoke, `cargo-deny`), `lint-infra` (`shellcheck`, `yamllint`, `hadolint`), `ui-build`, 6-service Buildx GHA-cached `docker-build` (`setup-buildx-action@v4`, `build-push-action@v7`), and the single **`CI Gate`** aggregator. |
| **`security.yml`** | Push / PR / weekly cron | `cargo-deny`, `cargo check --workspace --all-features --locked`, UI `npm audit --omit=dev --audit-level=high`, **Trivy filesystem/IaC scan** (`aquasecurity/trivy-action@v0.36.0`) uploading SARIF via `github/codeql-action/upload-sarif@v4`, and secret/Docker hardening checks. |
| **`pr-hygiene.yml`** | PR events on `main` | Enforces Conventional Commit PR titles, blocks `.env`/private keys, and gates protected guardrail files (`deny.toml`, `scripts/check-architecture.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/src/lib.rs`, `.github/workflows/*`, `infra/github/*`) behind `dependabot[bot]`, label `allow-guardrail-change`, or repo owner `Guardrail-Change: <reason>`. |
| **`release.yml`** | Push tag `v*` / manual | Verifies full gates, packages OpenAPI contracts + `SHA256SUMS.txt`, builds & pushes **8 multi-arch (`linux/amd64,linux/arm64`) images** (`api-gateway`, `event-worker`, `ml-service`, `migrator`, `factory-control`, `ui`, `db`, `tools`) to `ghcr.io` with SPDX SBOM, `provenance: mode=max`, `attest-build-provenance`, keyless Cosign OIDC signing, and creates the GitHub Release from `CHANGELOG.md`. |
| **`ghcr-cleanup.yml`** | Monthly cron / manual | Prunes untagged GHCR manifests older than 30 days while keeping the 5 most recent (`snok/container-retention-policy@v3.1.0`). |
| **`wiki-sync.yml`** | Push to `main` (`docs/wiki/**`) | Mirrors `docs/wiki/*.md` (excluding `README.md`) to the live GitHub Wiki automatically. |
| **`.github/dependabot.yml`** | Weekly | Grouped minor/patch updates for Cargo, npm (`/ui`), Docker, and GitHub Actions. |

## Strict GitHub Rulesets

Rulesets are version-controlled under `infra/github/` and applied via `./scripts/apply-branch-protection.sh`:

- **`main-strict-pr-only` (`infra/github/main-ruleset.json`):** zero bypass (`bypass_actors: []`), squash-only linear history, deletion & non-fast-forward blocked, required thread resolution, strict status checks: **`CI Gate`**, **`Dependency, Secret & Posture Audit`**, **`PR Hygiene & Guardrail Check`**.
- **`immutable-release-tags` (`infra/github/tag-ruleset.json`):** blocks deletion and force-update on `refs/tags/v*`.

See [GIT_WORKFLOW.md](GIT_WORKFLOW.md) and [RELEASE_PROCESS.md](RELEASE_PROCESS.md) for day-to-day commands.

## Local Parity

```bash
make install-hooks                              # Enable .githooks/pre-commit + .githooks/pre-push
make check                                      # Arch, docs, freshness, lifecycle, fmt, clippy, test, env-sync, check-migrations, deny
make contracts                                  # Regenerate OpenAPI JSON + TS DTOs
./scripts/apply-branch-protection.sh --dry-run  # Preview ruleset & repo merge settings
```
