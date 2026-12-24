# Security Policy

## Reporting a Vulnerability

Do **not** open a public issue for security vulnerabilities. Contact the maintainers privately with reproduction steps, affected component/commit, and impact assessment.

## Security Baseline

- **Authentication on All `/api/*`:** `app-auth` (`SingleOwnerAuth` with Argon2id + HMAC cookies/API keys) is enforced in all environments; login is rate-limited via `app-resilience::RateLimiter`.
- **Zero Secrets in Git:** Only `.env.example` is committed (synced non-destructively via `cargo factory env-sync`). Production secrets live in OpenBao (`app-secrets`), are wrapped in `SecretString` (redacted in `Debug`/`Display`), and `APP_ENV=production` rejects all 5 default dev secrets.
- **HTTP Hardening:** `app_http::observe_router` enforces a 2 MiB default request body limit, `x-content-type-options: nosniff`, and `cache-control: no-store` on `/api/*`.
- **Network Isolation:** Services run on an `internal: true` Docker network. Inbound traffic enters only through Caddy (`ingress`); outbound traffic traverses Envoy (`egress`), with internal DNS bypass via `no_proxy`.
- **Container Hardening:** Production Rust images run as unprivileged UID `10001` with `cap_drop: [ALL]`, `no-new-privileges:true`, log rotation, and explicit `HEALTHCHECK`.
- **Safe Rust & Supply Chain:** `unsafe_code = "forbid"` is enforced workspace-wide; `cargo-deny` enforces approved OSS licenses, yanked-crate denial, and advisory checks in CI.
- **SQL & Blob Safety:** Runtime queries use SeaORM or parameterized SQL inside transactions; export tables are allowlisted; `LocalFsBlobStore` rejects path traversal and absolute keys.
