# Release Process & GHCR Publishing

Every release is reproducible, contract-checked, multi-arch (`linux/amd64` + `linux/arm64`), SBOM-annotated, provenance-attested, and keyless Cosign-signed on GitHub Container Registry (`ghcr.io`).

## Release & GHCR Pipeline

```mermaid
flowchart TD
    Prep["scripts/cut-release.sh --version X.Y.Z"] --> PR["PR to main (passes CI Gate + Security + PR Hygiene)"]
    PR --> Tag["Annotated SemVer tag vX.Y.Z"]
    Tag --> Verify["release.yml: Verify (check-all, check-migrations, OpenAPI bundle)"]
    Verify --> Publish["publish-images (8 multi-arch images -> ghcr.io)"]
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
| `ui` | `ui/Dockerfile` | React 19 + `shadcn/ui` PWA served by Caddy |
| `db` | `infra/db/Dockerfile` | PostgreSQL 17 + `pgvector` + `export-db` |
| `tools` | `infra/docker/Dockerfile.tools` | Pinned Rust + CodeGraph + Beads + linters |

## Step-by-Step Checklist

1. Ensure all targeted PRs are squash-merged to `main` and `CI Gate` is green.
2. Take a safety backup (`make backup`) before deploying any schema changes.
3. Run `./scripts/cut-release.sh --version X.Y.Z` on a release branch (`release/vX.Y.Z`), open a PR, and merge.
4. Push the annotated SemVer tag (`git tag -a vX.Y.Z -m "Release vX.Y.Z" && git push origin vX.Y.Z`).
5. Wait for `.github/workflows/release.yml` to publish all 8 multi-arch images, attach SBOM/provenance/Cosign signatures, and create the GitHub Release.
6. Pull zero-compile images anywhere via `make up-ghcr` or `./scripts/deploy-solo.sh --prod --pull --version vX.Y.Z`.
7. Old untagged GHCR manifests are pruned automatically by `.github/workflows/ghcr-cleanup.yml`.

See also [CI/CD Setup](CI_CD_SETUP.md) and [Production Operations](PRODUCTION_OPS.md).
