# Security, Secrets & Docker

Security is layered across authentication, secret management, egress isolation, container hardening, and supply-chain attestation.

## Runtime & Supply-Chain Posture

- **Authentication (`crates/app-auth`):** Argon2id owner password hashing (`OWNER_PASSWORD_HASH`), constant-time SHA-256 comparison, CSRF protection, `session_version`, `HttpOnly` + `Secure` (prod) session cookies, `X-API-Key` & `Authorization: ApiKey`, and per-`(ip, username)` rate limiting (`429` + `Retry-After`).
- **Secret Manager (OpenBao Raft + TLS 1.2+ in Prod):** Dev runs `-dev` mode; production (`compose.prod.yaml`) runs persistent Raft storage with internal TLS (`infra/openbao/prod-config.hcl`, bootstrapped via `./scripts/init-openbao-prod.sh --init` / `--unseal`, strict CA/key directory separation, `bao status` healthcheck). `hydrate_config_secrets` runs via `load_raw -> hydrate -> validate` across services; `SecretString` redacts values and zeroes memory on drop.
- **Isolated Webhook Secret:** Inbound HMAC-SHA256 verification uses dedicated `WEBHOOK_SIGNING_SECRET` (never falls back to `OWNER_API_KEY`).
- **Container Hardening:** Multi-stage non-root (`USER appuser`, `STOPSIGNAL SIGTERM`) images, `cap_drop: [ALL]`, `no-new-privileges:true` across core/obs/llm services, `read_only` + `tmpfs` in `compose.prod.yaml`, `shm_size: 256mb` on `db`, `internal: true` network, Envoy HTTPS `CONNECT` allowlist, Caddy `forward_auth` on ops endpoints, `HEALTHCHECK`, log rotation, and `SIGTERM` graceful shutdown.
- **Automated Supply-Chain Security:**
  - `cargo-deny` (100% free OSS licenses & advisories, `--all-features`)
  - UI `npm audit --omit=dev --audit-level=high`
  - **Blocking Trivy filesystem/IaC AND container image scans** (`exit-code: "1"`, `ignore-unfixed: true`, `aquasecurity/trivy-action@v0.36.0`) before SLSA attestation & Cosign signing
  - **Native GitHub CodeQL `code_scanning` ruleset gate** blocking `high_or_higher` security alerts and `errors`
  - Multi-arch GHCR images (9 out-of-the-box) with **SPDX SBOM**, **SLSA `provenance: mode=max`**, and **keyless Cosign OIDC signing**
  - Pinned immutable infra image tags (zero `:latest`/`:stable` tags enforced by `arch-tests`)
  - Encrypted backups (`scripts/backup.sh` + OpenBao Raft snapshot + `.sha256` + `--profile backup` Restic & rclone) verified by `scripts/restore-drill.sh`
