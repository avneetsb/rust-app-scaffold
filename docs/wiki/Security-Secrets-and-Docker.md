# Security, Secrets & Docker

Security is layered across authentication, secret management, egress isolation, container hardening, and supply-chain attestation.

## Runtime & Supply-Chain Posture

- **Authentication (`crates/app-auth`):** Argon2id owner password hashing (`OWNER_PASSWORD_HASH`), constant-time SHA-256 comparison, CSRF protection, `session_version`, `HttpOnly` + `Secure` (prod) session cookies, `X-API-Key` & `Authorization: ApiKey`, and per-`(ip, username)` rate limiting (`429` + `Retry-After`).
- **Secret Manager (OpenBao KVv2):** `hydrate_config_secrets` runs in `api-gateway`, `event-worker`, `ml-service`, and `factory-control` when `OPENBAO_HYDRATE=true`. `SecretString` redacts values in `Debug`/`Display`/JSON errors.
- **Isolated Webhook Secret:** Inbound HMAC-SHA256 verification uses dedicated `WEBHOOK_SIGNING_SECRET` (never falls back to `OWNER_API_KEY`).
- **Container Hardening:** Multi-stage non-root (`USER appuser`) images, `cap_drop: [ALL]`, `no-new-privileges:true`, `read_only` + `tmpfs` in `compose.prod.yaml`, `internal: true` network, Envoy HTTPS `CONNECT` allowlist, Caddy `forward_auth` on ops endpoints, `HEALTHCHECK`, log rotation, and `SIGTERM` graceful shutdown.
- **Automated Supply-Chain Security:**
  - `cargo-deny` (100% free OSS licenses & advisories, `--all-features`)
  - UI `npm audit --omit=dev --audit-level=high`
  - **Trivy filesystem/IaC scan** (`aquasecurity/trivy-action@v0.36.0`) uploading SARIF via `upload-sarif@v4`
  - Multi-arch GHCR images with **SPDX SBOM**, **SLSA `provenance: mode=max`**, and **keyless Cosign OIDC signing**
  - Encrypted backups (`scripts/backup.sh` + `.sha256` + `rclone`) verified by `scripts/restore-drill.sh`
