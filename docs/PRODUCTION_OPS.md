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

- Sets `APP_ENV=production` across Rust services so [AppConfig](CONFIGURATION.md) enforces non-default secrets (preferring Argon2id `OWNER_PASSWORD_HASH`).
- Applies `restart: always`, container `deploy.resources.limits` (CPU and memory caps), and `read_only: true` with `tmpfs: [/tmp]` where safe.
- Omits `scaffold-demo` routes and images from production ingress (`infra/ingress/Caddyfile.prod`).

### Opt-In Access Profiles

1. **Private Tailnet HTTPS (`--profile tailnet`):**
   - Uses `tailscale/tailscale:stable` in userspace mode with `infra/prod/tailscale-serve.json` proxying private HTTPS directly to `http://ingress:80`.
   - Zero open router ports required. Configure `TS_HOSTNAME`, `TS_AUTHKEY`, and optional `TS_EXTRA_ARGS` in `.env`, then run `make up-prod-tailnet`.
2. **Public Domain HTTPS (`--profile public`):**
   - Uses `caddy:2-alpine` with `infra/ingress/Caddyfile.prod` for automatic Let's Encrypt TLS, `Strict-Transport-Security`, and `forward_auth` gating `/metrics`, `/prometheus/*`, and `/alerts/*`.
   - Configure `PUBLIC_DOMAIN` and `ACME_EMAIL` in `.env`, then run `make up-prod-public`.

## Hexagonal LLM Port (`crates/app-llm`)

`crates/app-llm` exposes a single `LlmClient` port (`complete`, `chat`, `provider_name`, `default_model`) strictly over `app_pools::HttpClientPool`, guarded by `app_resilience::RateLimiter` and `app_resilience::CircuitBreaker`:

- `ollama` — local inference via `--profile llm` (`OLLAMA` added to `HttpClientPool` `no_proxy`).
- `openai` / `openai_compatible` — OpenAI, OpenRouter, vLLM, or `llama.cpp` (`/v1/chat/completions`).
- `anthropic` — Anthropic Messages API (`/v1/messages`, requires `LLM_API_KEY`).
- `memory` / `noop` — deterministic `InMemoryLlmClient` fake for offline tests.

Configure via `LLM_PROVIDER`, `LLM_BASE_URL`, `LLM_MODEL`, `LLM_API_KEY`, and `LLM_RATE_LIMIT_RPM` in `.env`.

## Alertmanager Forwarding to `app-notify`

`infra/observability/alertmanager/alertmanager.yml` posts firing and resolved alert batches to `http://api-gateway:3000/api/v1/alerts/webhook` using `Authorization: ApiKey <OWNER_API_KEY>` (written at startup with mode `0600` to `/tmp/alertmanager-api-key`). `api-gateway` shares `app_notify::build_notifier` with `event-worker` so alerts route automatically to `ntfy`, HMAC-signed webhooks, or structured logs.

## Encrypted Backups & Automated Restore Drill

- `scripts/backup.sh` creates a compressed PostgreSQL dump + `blobs_data` archive, writes a `.sha256` checksum manifest, optionally encrypts with AES-256-CBC (`BACKUP_PASSPHRASE`), and optionally uploads off-machine via containerized `rclone/rclone:latest` when `BACKUP_RCLONE_REMOTE` is set (refusing unencrypted remote uploads by default).
- `scripts/restore-drill.sh` (or `make restore-drill`) verifies checksums, decrypts if needed, starts an isolated `tmpfs` PostgreSQL instance from `compose.test.yaml`, restores `appdb.dump`, checks row counts for `items`, `background_jobs`, and `telemetry_events`, verifies `blobs.tar.gz`, and tears down cleanly.

## Zero-Downtime Solo Deploy & Auto-Rollback

`scripts/deploy-solo.sh` (or `make deploy-solo`) validates merged Compose config, tags existing `:local` images as `:rollback`, attempts a pre-deploy `cargo factory snapshot`, builds and runs `migrator`, rolls out with `--wait`, and verifies `/healthz`, `/readyz`, and authenticated `/api/v1/meta`. Any failure automatically restores `:rollback` tags and restarts the previous stack.

```bash
./scripts/deploy-solo.sh --dry-run --prod --profile tailnet
```

See also [Observability](OBSERVABILITY.md), [Security & Secrets](SECURITY_AND_SECRETS.md), and [Configuration](CONFIGURATION.md).
