# 03 — Zero-Downtime Upgrade & Rollback

Upgrade your running stack using signed multi-arch GHCR images (`amd64` + `arm64`) with pre-deploy safety checks and automatic rollback if health probes fail.

## Pre-Upgrade Checklist

1. Create a fresh backup (`make backup`) — especially before a minor/major version bump.
2. Check pending migrations for destructive SQL:
   ```bash
   cargo factory check-migrations
   ```
3. Preview the deployment plan without making changes:
   ```bash
   ./scripts/deploy-solo.sh --dry-run --prod --pull --version v1.0.0 --profile tailnet
   ```

## Verify Image Signatures & Provenance (Optional, Recommended)

```bash
cosign verify \
  --certificate-identity-regexp="https://github.com/avneetsb/rust-app-scaffold/.github/workflows/release.yml@refs/tags/.*" \
  --certificate-oidc-issuer="https://token.actions.githubusercontent.com" \
  ghcr.io/avneetsb/rust-app-scaffold/api-gateway:v1.0.0

gh attestation verify "oci://ghcr.io/avneetsb/rust-app-scaffold/api-gateway:v1.0.0" \
  --repo "avneetsb/rust-app-scaffold"
```

## Execute Zero-Downtime Upgrade

```bash
./scripts/deploy-solo.sh --prod --pull --verify-signatures --version v1.2.0 --profile tailnet
```

What `deploy-solo.sh` does automatically:
1. Validates merged Compose config, auto-detects `https://${PUBLIC_DOMAIN}` for `--profile public`, and checks `infra/openbao/certs/ca/ca.crt` exists in `--prod` mode.
2. Tags existing `:local` **or active GHCR** images as `:rollback`.
3. Runs a `cargo factory snapshot --label pre-deploy` (or `./scripts/backup.sh` in `--pull` mode without host `cargo`).
4. Pulls target images, optionally verifies keyless Cosign OIDC signatures (`--verify-signatures`), runs the one-shot `migrator`, brings services up with `--wait`.
5. Probes `/healthz`, `/readyz`, and authenticated `/api/v1/meta`. On any failure, automatically restores `:rollback` tags, restarts the previous stack, and reminds you that DB migrations are not auto-reversed.

## Manual Rollback

- **Registry `:latest` rollback:** Trigger `.github/workflows/rollback.yml` (`workflow_dispatch`, confirm `ROLLBACK`) to re-tag `:latest` back to a previous `vX.Y.Z` digest.
- **Code/container rollback:** Re-run `./scripts/deploy-solo.sh --prod --pull --version <previous-tag> --profile tailnet`.
- **Local dev Git + DB snapshot undo:** Preview with `cargo factory undo`, then apply with `cargo factory undo --tag <tag> --apply`.
- **Schema/data rollback:** Follow [01 — Backup & Disaster Recovery](01-backup-and-disaster-recovery.md).

See also [Release Process](../RELEASE_PROCESS.md).
