# Security Policy

## Supported Versions

Only the latest stable release line receives security fixes and multi-arch GHCR container updates.

| Version | Supported |
|---------|-----------|
| `1.x` | Yes |
| `< 1.0` | No |

## Private Vulnerability Reporting

Do **not** open a public issue for security vulnerabilities.

1. Use GitHub's **Security → Advisories → Report a vulnerability** form (Private Vulnerability Reporting is enabled via `infra/github/repo-settings.json` and `./scripts/bootstrap-github-repo.sh`).
2. Include reproduction steps, affected component/commit or container digest, and impact assessment.
3. Maintainers will acknowledge receipt promptly and coordinate a fix, advisory, and patched release tag.

## Security Baseline

- **Authentication on All `/api/*`:** `app-auth` (`SingleOwnerAuth` with Argon2id + HMAC cookies/API keys) is enforced in all environments; login is rate-limited via `app-resilience::RateLimiter`.
- **Zero Secrets in Git:** Only `.env.example` is committed (synced non-destructively via `cargo factory env-sync`). Production secrets live in OpenBao (`app-secrets`), are wrapped in `SecretString` (redacted in `Debug`/`Display`), and `APP_ENV=production` rejects all default dev secrets.
- **Isolated Webhook Secret:** Inbound HMAC-SHA256 verification uses dedicated `WEBHOOK_SIGNING_SECRET` (never falls back to `OWNER_API_KEY`).
- **HTTP Hardening:** `app_http::observe_router` enforces a 2 MiB default request body limit, `x-content-type-options: nosniff`, and `cache-control: no-store` on `/api/*`.
- **Network Isolation:** Services run on an `internal: true` Docker network. Inbound traffic enters only through Caddy (`ingress`); outbound traffic traverses Envoy (`egress`), with internal DNS bypass via `no_proxy`.
- **Container & Supply-Chain Hardening:** Non-root UID `10001`, `cap_drop: [ALL]`, `no-new-privileges:true`, Trivy SARIF scanning, `cargo-deny` OSS/advisory gates, SPDX SBOM, SLSA provenance attestations, and keyless Cosign OIDC signatures on every GHCR release package.
- **Safe Rust & Data Safety:** `unsafe_code = "forbid"` is enforced workspace-wide; runtime queries use SeaORM or parameterized SQL inside transactions; `cargo factory check-migrations` guards against destructive `up()` migrations; `LocalFsBlobStore` rejects path traversal.
