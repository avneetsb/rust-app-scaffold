# Security Policy

## Reporting a Vulnerability
Do **not** open a public issue for security vulnerabilities. Contact the maintainers privately with reproduction steps, affected component/commit, and impact assessment.

## Security Baseline
- **Zero Secrets in Git:** Only `.env.example` is committed; production secrets live in OpenBao (`app-secrets`) and are wrapped in `SecretString` (redacted in `Debug`/`Display`).
- **Network Isolation:** Services run on an `internal: true` Docker network. Inbound traffic enters only through Caddy (`ingress`); outbound traffic traverses Envoy (`egress`).
- **Non-Root Containers:** Production Rust service images run as unprivileged UID `10001`.
- **Safe Rust:** `unsafe_code = "forbid"` is enforced workspace-wide.
- **Supply Chain:** `cargo-deny` enforces approved OSS licenses, yanked-crate denial, and advisory checks in CI.
- **SQL Safety:** All runtime queries use SeaORM or parameterized SQL; export tables are allowlisted.
