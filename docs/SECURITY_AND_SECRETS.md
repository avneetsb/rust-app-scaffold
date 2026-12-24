# Enforced Standards: Rust, UI, Docker & Secret Management

## Rust Standards (Enforced via `Cargo.toml` + `clippy.toml` + `check-architecture.sh`)
- `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `dbg_macro = "deny"`.
- Shared logic lives in `crates/*`; `services/*` must never cross-import each other.
- All DB, Redis, HTTP, NATS, log, async, and write pooling lives in `crates/app-pools`.
- Every HTTP service must attach `app_http::observe_router` and export `/metrics` + `/openapi.json`.
- Zero paid/BSL/SSPL/RSAL crates (`cargo deny check advisories bans licenses sources`).

## UI Standards (`ui/components.json` + ESLint + TypeScript Strict)
- Base primitives come from [shadcn/ui](https://github.com/shadcn-ui/ui).
- Extended components must be searched on [AllShadcn](https://allshadcn.com/) before writing custom primitives.
- Use semantic CSS variables (`bg-background`, `text-foreground`, `bg-primary`, etc.) so both light and dark modes stay crisp.

## Docker Standards (`compose.yaml` + `Dockerfile.rust`)
- Multi-stage builds with unprivileged `USER appuser` (UID `10001`).
- Explicit `HEALTHCHECK` on every long-running service.
- `internal: true` network isolation with Caddy ingress and Envoy egress only.
- Dynamic naming via `${PROJECT_NAME:-...}` and `${<SERVICE>_NAME:-...}`.

## Secret Management Standards (OpenBao + `SecretString`)
- Never commit `.env`, private keys, certificates, or unseal keys.
- Wrap runtime secrets in `app_core::SecretString` (redacted in `Debug` & `Display`).
- Store production secrets in **OpenBao KVv2** (`app-secrets`), never hardcoded in source or Compose YAML.
- `APP_ENV=production` refuses to boot with the default dev OpenBao token.
