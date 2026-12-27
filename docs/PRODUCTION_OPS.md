# Production Single-Owner Operations

Phase 4 adds hardened, zero-overhead production operations designed for a single owner running the entire stack autonomously on one machine or VPS.

## Architecture Overview

```mermaid
flowchart TD
    Owner["Single Owner (Browser / Mobile)"] --> Tailnet["Tailscale Serve (--profile tailnet)"]
    Owner --> Public["Caddy Auto-TLS + HSTS (--profile public)"]
    Tailnet --> Ingress["ingress (Caddy :80)"]
    Public --> Gateway["api-gateway (APP_ENV=production)"]
    Ingress --> Gateway
    Gateway --> Notify["app-notify (ntfy / HMAC Webhook)"]
    AlertMgr["Alertmanager (ApiKey auth)"] -->|"POST /api/v1/alerts/webhook"| Gateway
    Gateway --> LlmPort["app-llm (LlmClient Port)"]
    LlmPort --> Ollama["Ollama (--profile llm)"]
    LlmPort --> CloudLlm["OpenAI-compatible / Anthropic"]
    Backup["scripts/backup.sh (AES-256 + SHA-256)"] --> Rclone["rclone container (optional off-machine)"]
    Backup --> Drill["scripts/restore-drill.sh (ephemeral tmpfs PG)"]
```

## Production Hardening Overlay (`compose.prod.yaml`)

`compose.prod.yaml` hardens the lean core stack without requiring any paid services or extra runtime containers by default:

- Sets `APP_ENV=production` across Rust services so [AppConfig](CONFIGURATION.md) enforces non-default secrets (preferring Argon2id `OWNER_PASSWORD_HASH`) and HTTPS OpenBao transport (`OPENBAO_ADDR=https://openbao:8200`).
- Runs **OpenBao in persistent Raft + TLS mode** (`infra/openbao/prod-config.hcl`, bootstrapped via `./scripts/init-openbao-prod.sh --init`, unsealed via `--unseal`) with strict CA/key directory separation (`/openbao/ca:ro` for app services, `/openbao/certs:ro` for `openbao` only).
- Applies `restart: always`, container `deploy.resources.limits` (CPU and memory caps, including optional `prometheus`, `tempo`, `grafana`, and `alertmanager`), `shm_size: 256mb` on `db`, `cap_drop: [ALL]` on `openbao`/`tailscale`/`ingress-public` (`NET_BIND_SERVICE` only on `ingress-public`), and `read_only: true` with `tmpfs: [/tmp]` where safe.
- Omits `scaffold-demo` routes and images from production ingress (`infra/ingress/Caddyfile.prod`), and gates `scaffold-demo` behind `--profile demo` (`required: false` on `ingress` `depends_on`, enabled automatically by dev `Makefile`/`justfile` targets and omitted in prod).
- Excludes dev-only `tier="studio"` (`factory-control`) from Prometheus `ServiceDown` alerts, configures `ui/Caddyfile` with `persist_config off` for `read_only: true`, and overrides Grafana `GF_SERVER_ROOT_URL` via `GRAFANA_ROOT_URL`.

### Opt-In Access Profiles

1. **Private Tailnet HTTPS (`--profile tailnet`):**
   - Uses `tailscale/tailscale:stable` in userspace mode with `infra/prod/tailscale-serve.json` proxying private HTTPS directly to `http://ingress:80`.
   - Zero open router ports required. Configure `TS_HOSTNAME`, `TS_AUTHKEY`, and optional `TS_EXTRA_ARGS` in `.env`, then run `make up-prod-tailnet`.
2. **Public Domain HTTPS (`--profile public`):**
   - Uses `caddy:2-alpine` with `infra/ingress/Caddyfile.prod` (dedicated `caddy_public_data`/`caddy_public_config` volumes, internal `:8080/healthz` probe, and `# FACTORY_ANCHOR:caddy_routes`) for automatic Let's Encrypt TLS, `Strict-Transport-Security`, and `forward_auth` gating `/metrics`, `/prometheus/*`, and `/alerts/*`.
   - Configure `PUBLIC_DOMAIN`, `ACME_EMAIL`, and optional `GRAFANA_ROOT_URL` in `.env`, then run `make up-prod-public`.

## Hexagonal LLM Port (`crates/app-llm`)

`crates/app-llm` exposes a single `LlmClient` port (`complete`, `chat`, `provider_name`, `default_model`) strictly over `app_pools::HttpClientPool`, guarded by `app_resilience::RateLimiter` and `app_resilience::CircuitBreaker`:

- `ollama` — local inference via `--profile llm` (`OLLAMA` added to `HttpClientPool` `no_proxy`).
- `openai` / `openai_compatible` — OpenAI, OpenRouter, vLLM, or `llama.cpp` (`/v1/chat/completions`).
- `anthropic` — Anthropic Messages API (`/v1/messages`, requires `LLM_API_KEY`).
- `memory` / `noop` — deterministic `InMemoryLlmClient` fake for offline tests.

Configure via `LLM_PROVIDER`, `LLM_BASE_URL`, `LLM_MODEL`, `LLM_API_KEY`, and `LLM_RATE_LIMIT_RPM` in `.env`.

## Alertmanager Forwarding to `app-notify`

`infra/observability/alertmanager/alertmanager.yml` posts firing and resolved alert batches to `http://api-gateway:3000/api/v1/alerts/webhook` using `Authorization: ApiKey <OWNER_API_KEY>` (written at startup with mode `0600` to `/tmp/alertmanager-api-key`). `api-gateway` shares `app_notify::build_notifier` with `event-worker` so alerts route automatically to `ntfy`, HMAC-signed webhooks, or structured logs.

For **zero-SPOF alerting** (so critical `ServiceDown` alerts still deliver even when `api-gateway` is offline), set `ALERTMANAGER_FALLBACK_WEBHOOK_URL` in `.env` (for example an `ntfy.sh` HTTPS topic allowed by `infra/egress/envoy.yaml`). Alertmanager's entrypoint renders `/tmp/alertmanager.yml` at boot with a secondary webhook routed through `EGRESS_PROXY_URL` (`http://egress:3128`).

## Encrypted Backups & Automated Restore Drill

- `scripts/backup.sh` creates a verified non-empty compressed PostgreSQL dump + `blobs_data` archive, captures a best-effort **OpenBao Raft snapshot** (`bao operator raft snapshot save`) when prod OpenBao is running & unsealed, supports opt-in encrypted `.env` inclusion (`BACKUP_INCLUDE_ENV=1`, strictly requiring `BACKUP_PASSPHRASE`), writes a `.sha256` checksum manifest, optionally encrypts with AES-256-CBC (`BACKUP_PASSPHRASE`), optionally prunes local archives older than `BACKUP_RETENTION_DAYS`, and optionally uploads off-machine via containerized `rclone/rclone:1.76.1` when `BACKUP_RCLONE_REMOTE` is set (refusing unencrypted remote uploads by default).
- Opt-in **`--profile backup` (`compose.backup.yaml`)** schedules continuous off-site backups with **both Restic (`restic/restic:0.19.0`) and rclone (`rclone/rclone:1.76.1`)** hardened with `cap_drop: [ALL]` and `no-new-privileges:true`.
- `scripts/restore.sh` validates archive existence, **requires `.sha256` checksums** by default (pass `--skip-checksum` to override), stops active app writers (`api-gateway`, `event-worker`, `ml-service`) during `pg_restore` and restarts them afterwards, restores with `--no-owner --no-privileges`, and replaces `blobs_data` including dotfiles (`find /data -mindepth 1 -delete`).
- `scripts/restore-drill.sh` (or `make restore-drill`) verifies checksums, decrypts if needed, starts an isolated `tmpfs` PostgreSQL instance from `compose.test.yaml`, restores `appdb.dump`, checks row counts for `items`, `background_jobs`, and `telemetry_events`, verifies `blobs.tar.gz`, and tears down cleanly.
- `scripts/doctor-prod.sh` (or `make doctor-prod`) runs a zero-secret-leak production readiness audit covering OpenBao CA cert, `APP_ENV`, non-default secret presence (booleans only), `compose.prod.yaml` validation, disk free space, backup recency, and off-site backup config.

## Zero-Downtime Solo Deploy & Auto-Rollback

`scripts/deploy-solo.sh` (or `make deploy-solo`) verifies `infra/openbao/certs/ca/ca.crt` exists in `--prod` mode, auto-detects `https://${PUBLIC_DOMAIN}` when `--profile public` is enabled, validates merged Compose config, tags existing `:local` **or active GHCR (`--pull`)** images as `:rollback`, runs a pre-deploy `cargo factory snapshot` (or `./scripts/backup.sh` in `--pull` mode without host `cargo`), optionally verifies **keyless Cosign OIDC signatures** (`--verify-signatures`), builds/pulls and runs `migrator`, rolls out with `--wait`, and verifies `/healthz`, `/readyz`, and authenticated `/api/v1/meta`. Any failure automatically restores `:rollback` tags, restarts the previous stack, and reminds operators that DB migrations are not auto-reversed.

```bash
./scripts/deploy-solo.sh --dry-run --prod --profile tailnet
```

See also [Observability](OBSERVABILITY.md), [Security & Secrets](SECURITY_AND_SECRETS.md), and [Configuration](CONFIGURATION.md).
