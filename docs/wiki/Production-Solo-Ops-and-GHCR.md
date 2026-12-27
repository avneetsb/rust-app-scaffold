# Production Solo Ops & GHCR

Deploy a single-owner stack reliably with zero local compilation using signed multi-arch GitHub Container Registry (GHCR) packages, hardened production overlays, encrypted backups, and verified restore drills.

## Deployment & Rollback Flow

```mermaid
flowchart LR
  Tag["Tag vX.Y.Z (Immutable)"] --> Rel["release.yml (amd64 + arm64 + SBOM + SLSA + Cosign)"]
  Rel --> GHCR["ghcr.io/avneetsb/rust-app-scaffold/*"]
  GHCR -->|"deploy-solo.sh --prod --pull --version v1.0.0"| TagRB["Tag :rollback Images"]
  TagRB --> Pull["Pull + Run Migrator"]
  Pull --> Up["docker compose up -d --no-build --wait"]
  Up --> Probe{"/healthz + /readyz + /api/v1/meta"}
  Probe -- "Pass" --> Done["Healthy Production Stack"]
  Probe -- "Fail" --> Rollback["Auto-Restore :rollback Images"]
```

## Access Profiles (`compose.prod.yaml`)

- **Private Tailnet (`--profile tailnet`):** Exposes your app over private Tailscale HTTPS (`infra/prod/tailscale-serve.json`) with zero open public ports.
- **Public Auto-TLS (`--profile public`):** Uses Caddy Let's Encrypt HTTPS (`infra/ingress/Caddyfile.prod`) with HSTS, `forward_auth` on ops endpoints, and zero `/demo/` or `/studio-api/` routes.

## Multi-Arch GHCR Packages (`compose.ghcr.yaml`)

**9 images** are published on every `v*` tag (or 8 after `scripts/remove-demo.sh --apply`): `api-gateway`, `event-worker`, `ml-service`, `migrator`, `factory-control`, `scaffold-demo` (inside `DEMO` markers), `ui`, `db`, and `tools`.

```bash
# Zero-compile pull start
make up-ghcr

# Zero-downtime production update with CA preflight, Cosign verify, pre-deploy backup & GHCR :rollback
./scripts/deploy-solo.sh --prod --pull --verify-signatures --version v1.2.0 --profile tailnet

# Production readiness doctor (zero secret values printed)
make doctor-prod
```

## Encrypted Backups, `--profile backup` & Restore Drills

- `scripts/backup.sh` archives verified non-empty PostgreSQL `pg_dump` + `blobs_data` + best-effort OpenBao Raft snapshot + optional encrypted `.env` (`BACKUP_INCLUDE_ENV=1`) with `.sha256` manifests, optional AES-256 encryption, `BACKUP_RETENTION_DAYS` pruning, and optional containerized `rclone:1.76.1` sync.
- Opt-in **`compose.backup.yaml` (`--profile backup`)** supports scheduled off-site backups using **both Restic (`0.19.0`) and rclone (`1.76.1`)**.
- `scripts/restore.sh` requires `.sha256` checksums by default (`--skip-checksum` to override), stops active app writers during `pg_restore` and restarts them afterwards, and replaces `blobs_data` including dotfiles.
- `scripts/restore-drill.sh` (`make restore-drill`) restores your backup into an isolated ephemeral `tmpfs` PostgreSQL container and verifies schema + row counts without touching production data.

See also [[Day-2 Solo Runbooks|Day-2-Solo-Runbooks]].
