# Enforced Standards: Rust, UI, Docker & Secret Management

Defense-in-depth is enforced automatically at compile time (`Cargo.toml` lints), architecture verification (`scripts/check-architecture.sh` + `crates/arch-tests`), container runtime (`compose.yaml`), and HTTP middleware (`app-auth` + `app-http`).

## Defense-in-Depth Architecture

```mermaid
flowchart TD
  Req["External HTTP Request"] --> Caddy["Caddy 2 Ingress (TLS/Ports Only)"]
  Caddy --> Headers["app_http::observe_router (2 MiB limit, nosniff, no-store)"]
  Headers --> Limit["app-resilience RateLimiter (Login 10/min)"]
  Limit --> Auth["app-auth require_auth (Session Cookie / API Key on /api/*)"]
  Auth --> Svc["Non-Root Service (UID 10001, cap_drop ALL, no-new-privileges)"]
  Svc --> Net["internal: true Docker Network"]
  Svc --> Secrets["OpenBao KVv2 + SecretString Redaction"]
  Svc --> Egress["Envoy 1.40 Allowlist Proxy (egress_net)"]
```

## Rust Standards (Enforced via `Cargo.toml` + `clippy.toml` + `check-architecture.sh`)

- `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `dbg_macro = "deny"`.
- Shared logic lives in `crates/*`; `services/*` must never cross-import each other.
- All DB, Redis, HTTP, NATS, log, async, and write pooling lives in `crates/app-pools` (with `no_proxy` bypass for internal services).
- Every HTTP service attaches `app_http::observe_router` and `app_http::shutdown_signal` (`SIGINT` + `SIGTERM`).
- Zero paid/BSL/SSPL/RSAL crates (`cargo deny check advisories bans licenses sources`).

## Authentication & HTTP Hardening

- **`app-auth`:** Enforced on **all `/api/*` routes in all environments** via `SingleOwnerAuth` — supports Argon2id `OWNER_PASSWORD_HASH` (preferred in prod; generate with `cargo factory hash-password`) and dev plaintext `OWNER_PASSWORD`, SHA-256 pre-hashed constant-time comparisons, `AUTH_SESSION_VERSION` instant revocation, `; Secure` cookie flag in production, and CSRF `Origin` validation on cookie-authenticated mutations.
- **`app-resilience`:** Login endpoint protected by bounded `RateLimiter` (`max_entries = 10_000`, `10 req/min` per `(client_ip, username)`), returning HTTP `429 Too Many Requests` with `Retry-After`.
- **Edge Protection:** Caddy gates `/metrics`, `/prometheus/*`, and `/alerts/*` via `forward_auth api-gateway:3000 { uri /api/v1/auth/me }`; Grafana anonymous access defaults to `false`.
- **Egress Allowlist:** Envoy supports HTTPS `CONNECT` tunneling restricted to explicit approved domains in `infra/egress/envoy.yaml`.
- **`app-http`:** Default `2 MiB` body limit, `x-content-type-options: nosniff`, `cache-control: no-store` on `/api/*`, and redacted `ErrorBody` JSON.

## UI Standards (`ui/components.json` + ESLint + TypeScript Strict)

- Base primitives come from [shadcn/ui](https://github.com/shadcn-ui/ui).
- Extended components must be searched on [AllShadcn](https://allshadcn.com/) before writing custom primitives.
- Use semantic CSS variables (`bg-background`, `text-foreground`, `bg-primary`, etc.) so both light and dark modes stay crisp.

## Docker Standards (`compose.yaml` + `Dockerfile.rust`)

- Multi-stage builds with unprivileged `USER appuser` (UID `10001`), writable `/data/blobs` volume mount.
- `cap_drop: ["ALL"]`, `security_opt: ["no-new-privileges:true"]`, `stop_grace_period: 30s`, and `json-file` log rotation (`10m × 3`).
- Explicit `HEALTHCHECK` on **every** service including `ingress`, `egress`, and `grafana`.
- `internal: true` network isolation with Caddy ingress and Envoy egress only.
- Dynamic naming via `${PROJECT_NAME:-...}` and `${<SERVICE>_NAME:-...}`.

## Secret Management Standards (OpenBao + `SecretString`)

- Never commit `.env`, private keys, certificates, or unseal keys (non-destructively synced via `cargo factory env-sync`).
- Wrap runtime secrets in `app_core::SecretString` (redacted in `Debug` & `Display`).
- Store production secrets in **OpenBao KVv2** (`app-secrets`), never hardcoded in source or Compose YAML.
- `APP_ENV=production` refuses to boot if **any** of the default dev secrets (`OPENBAO_TOKEN`, `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, `WEBHOOK_SIGNING_SECRET`, or `DATABASE_URL` containing `change-me-in-openbao`) remain set, or if `OWNER_PASSWORD_HASH` (Argon2id) or HTTPS `OPENBAO_ADDR` is missing.

## Production OpenBao Raft + Internal TLS CA Runbook

In development, `compose.yaml` starts OpenBao in `-dev` mode for zero-friction onboarding. In production (`compose.prod.yaml`), OpenBao switches to **persistent Raft storage** with **TLS 1.2+** (`infra/openbao/prod-config.hcl`) — never set `disable_mlock` (OpenBao 2.x removed `mlock` and rejects that directive).

### Strict Key Separation

`./scripts/init-openbao-prod.sh` uses containerized `alpine/openssl:latest` (zero host OpenSSL dependency) and stores generated files under gitignored `infra/openbao/certs/`:

| Directory | Contents | Mounted Into |
|-----------|----------|--------------|
| `infra/openbao/certs/private/` | `ca.key` (`0600`) | **Host only — never mounted** |
| `infra/openbao/certs/ca/` | `ca.crt` (`0644`, public Root CA) | `openbao` and Rust app services (`/openbao/ca:ro`) |
| `infra/openbao/certs/server/` | `server.crt` (`0644`), `server.key` (`0600` on Linux; `0644` fallback on macOS VirtioFS) | **`openbao` only** (`/openbao/certs:ro`) |

### First-Time Bootstrap, Unseal & Rotation

```bash
# 1. Generate internal CA + server cert, start prod OpenBao, run operator init (1 share/threshold 1),
#    save unseal-keys.json (mode 0600 — store an encrypted offline copy!), unseal & enable KVv2 secret/
./scripts/init-openbao-prod.sh --init

# 2. Unseal after container restart / host reboot
./scripts/init-openbao-prod.sh --unseal

# 3. Rotate internal TLS certificates (restarts OpenBao after rotation)
./scripts/init-openbao-prod.sh --force
docker compose -f compose.yaml -f compose.prod.yaml restart openbao
./scripts/init-openbao-prod.sh --unseal
```

> [!CAUTION]
> Back up `infra/openbao/unseal-keys.json` in your password manager immediately after `--init`. Never commit `infra/openbao/certs/` or `unseal-keys.json` (both are gitignored and blocked by `policy-proxy.sh` and `pr-hygiene.yml`).
