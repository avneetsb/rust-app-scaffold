# Release Process & GHCR Publishing

Every release is reproducible, contract-checked, multi-arch (`linux/amd64` + `linux/arm64`), SBOM-annotated, provenance-attested, and keyless Cosign-signed on GitHub Container Registry (`ghcr.io`).

## Release & GHCR Pipeline

```mermaid
flowchart TD
    Prep["scripts/cut-release.sh --version X.Y.Z"] --> PR["PR to main (passes CI Gate + Security + PR Hygiene)"]
    PR --> Tag["Annotated SemVer tag vX.Y.Z"]
    Tag --> Verify["release.yml: Verify (check-all, check-migrations, OpenAPI bundle)"]
    Verify --> Publish["publish-images (9 multi-arch images -> ghcr.io)"]
    Publish --> Attest["SBOM + SLSA Provenance + Keyless Cosign OIDC Sign"]
    Attest --> GHRel["GitHub Release (changelog notes + OpenAPI tar.gz + SHA256SUMS)"]
    GHRel --> Pull["Zero-compile pull: make up-ghcr / deploy-solo.sh --pull --version vX.Y.Z"]
```

## Published GHCR Images

| Package | Context / Dockerfile | Notes |
|---|---|---|
| `api-gateway` | `infra/docker/Dockerfile.rust` | OpenAPI 3.1 REST gateway |
| `event-worker` | `infra/docker/Dockerfile.rust` | JetStream consumer + `JobEngine` scheduler |
| `ml-service` | `infra/docker/Dockerfile.rust` | Pure-Rust ML inference service |
| `migrator` | `infra/docker/Dockerfile.rust` | One-shot SeaORM migrator |
| `factory-control` | `infra/docker/Dockerfile.rust` | Opt-in non-prod Factory Studio sidecar |
| `scaffold-demo` | `infra/docker/Dockerfile.rust` | Throwaway E2E demo (wrapped in `DEMO_BEGIN`/`DEMO_END`, stripped by `remove-demo.sh`) |
| `ui` | `ui/Dockerfile` | React 19 + `shadcn/ui` PWA served by Caddy |
| `db` | `infra/db/Dockerfile` | PostgreSQL 17 + `pgvector` + `export-db` |
| `tools` | `infra/docker/Dockerfile.tools` | Pinned Rust + CodeGraph + Beads + linters |

## Step-by-Step Checklist

1. Ensure all targeted PRs are squash-merged to `main` and `CI Gate` is green.
2. Take a safety backup (`make backup`) before deploying any schema changes.
3. Ensure `## [Unreleased]` in `CHANGELOG.md` contains detailed release bullets (`scripts/cut-release.sh` and `release.yml` fail fast if missing or empty).
4. Run `./scripts/cut-release.sh --version X.Y.Z` on a release branch (`release/vX.Y.Z`) — bumps `Cargo.toml`, syncs workspace versions in `Cargo.lock`, bumps `ui/package.json` + `ui/package-lock.json`, and rolls `CHANGELOG.md` — then open a PR (optionally with `auto-merge` label) and merge.
5. Push the annotated SemVer tag (`git tag -a vX.Y.Z -m "Release vX.Y.Z" && git push origin vX.Y.Z`) — publishing a release in the GitHub UI also triggers `release.yml`.
6. `.github/workflows/release.yml` enforces `docs/templates/RELEASE_NOTES_TEMPLATE.md` + `.github/release.yml`, builds & updates **all 9 native multi-arch (`linux/amd64` + `linux/arm64`) GHCR packages** (or 8 after `scripts/remove-demo.sh --apply`) with dynamic `OCI_SOURCE`, attaches SBOM/provenance/Cosign signatures, renders the exact digest table + auto-generated PR notes, and verifies the published release post-creation.
7. Pull zero-compile images anywhere via `make up-ghcr` or `./scripts/deploy-solo.sh --prod --pull --version vX.Y.Z`.
8. Old untagged GHCR manifests are pruned automatically by `.github/workflows/ghcr-cleanup.yml`.

See also [CI/CD Setup](CI_CD_SETUP.md) and [Production Operations](PRODUCTION_OPS.md).
