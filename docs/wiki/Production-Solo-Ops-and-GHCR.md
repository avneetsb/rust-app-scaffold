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

8 images are published on every `v*` tag: `api-gateway`, `event-worker`, `ml-service`, `migrator`, `factory-control`, `ui`, `db`, and `tools`.

```bash
# Zero-compile pull start
make up-ghcr

# Zero-downtime production update with health gate & automatic rollback
./scripts/deploy-solo.sh --prod --pull --version v1.0.0
```

## Encrypted Backups & Restore Drills

- `scripts/backup.sh` archives PostgreSQL `pg_dump` + `blobs_data` with `.sha256` manifests, optional AES-256 encryption, and optional containerized `rclone` off-machine sync.
- `scripts/restore-drill.sh` (`make restore-drill`) restores your backup into an isolated ephemeral `tmpfs` PostgreSQL container and verifies schema + row counts without touching production data.
