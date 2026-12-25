# Security, Secrets & Docker Hardening

Defense-in-depth spans compile-time Rust lints, HTTP middleware, OpenBao secret management, isolated Docker networking, and encrypted 1-click backups.

## Defense-in-Depth Flow

```mermaid
flowchart TD
  Client["External Request"] --> Caddy["Caddy 2 Ingress (Security Headers)"]
  Caddy --> Http["app_http::observe_router (2 MiB limit, nosniff, no-store)"]
  Http --> Rate["app-resilience RateLimiter (Login 10/min)"]
  Rate --> Auth["app-auth require_auth (Cookie / Bearer / X-API-Key)"]
  Auth --> Container["Non-Root UID 10001 (cap_drop ALL, no-new-privileges)"]
  Container --> Net["internal: true Network"]
  Container --> Bao["OpenBao KVv2 + SecretString"]
  Container --> Envoy["Envoy 1.40 Egress Proxy (egress_net)"]
```

## Key Controls

- **Authentication:** `app-auth` (`SingleOwnerAuth`) supports Argon2id `OWNER_PASSWORD_HASH` (or dev plaintext `OWNER_PASSWORD`), SHA-256 constant-time checks, `AUTH_SESSION_VERSION` revocation, production `; Secure` cookies, and CSRF `Origin` validation across **all `/api/*` routes**.
- **Edge & Egress:** Caddy protects `/metrics`, `/prometheus/*`, and `/alerts/*` via `forward_auth`; Envoy enforces an explicit domain allowlist with HTTP `CONNECT` HTTPS tunneling.
- **Secrets:** Never commit `.env` or private keys (blocked by `.githooks/pre-commit`, `check-architecture.sh`, and `security.yml`). `APP_ENV=production` rejects all 5 default dev secrets.
- **Containers:** Multi-stage builds, `USER appuser` (UID `10001`), `cap_drop: [ALL]`, `no-new-privileges:true`, `stop_grace_period: 30s`, `json-file` log rotation (`10m × 3`), and explicit `HEALTHCHECK` on every service including `ingress`, `egress` (HTTP/1.1 `/ready`), and `grafana`.
- **Backups:** `make backup` archives PostgreSQL `pg_dump`, `blobs_data` volume, `env.example`, and manifest (with optional AES-256 encryption via `BACKUP_PASSPHRASE`). Restore cleanly with `make restore ARCHIVE=...`.
- **Supply Chain:** `deny.toml` (`all-features = true`) blocks paid/BSL/SSPL/RSAL licenses and advisories; `security.yml` runs weekly Cargo + `npm audit` scans.
