# 02 — Secret Rotation & OpenBao Unseal

Production runs OpenBao with **persistent Raft storage** and **TLS 1.2+** (`infra/openbao/prod-config.hcl`). Never use `-dev` mode in production and never commit `infra/openbao/certs/` or `unseal-keys.json`.

## First-Time Production Init

```bash
./scripts/init-openbao-prod.sh --init
```

This generates an internal RSA-4096 Root CA (`private/ca.key` host-only, `ca/ca.crt` mounted read-only into app services) and OpenBao server cert (`server/*` mounted strictly into `openbao`), initializes Raft (1 share / threshold 1 for solo ops), saves `infra/openbao/unseal-keys.json` (`0600`), unseals, and enables KVv2 at `secret/`.

## Unseal After Reboot or Restart

```bash
./scripts/init-openbao-prod.sh --unseal
docker compose -f compose.yaml -f compose.prod.yaml exec openbao bao status
```

Expected output: `Initialized: true`, `Sealed: false`, `Storage Type: raft`.

## Rotate Internal TLS Certificates

```bash
./scripts/init-openbao-prod.sh --force
docker compose -f compose.yaml -f compose.prod.yaml restart openbao
./scripts/init-openbao-prod.sh --unseal
```

## Rotate Application Secrets & Revoke Sessions

1. **Owner password (Argon2id):** Generate a new PHC hash with `cargo factory hash-password` (or inside `make shell`), store it in `OWNER_PASSWORD_HASH` (or OpenBao `secret/app/auth`), and restart services.
2. **Instant session revocation (all browsers/tokens):** Increment `AUTH_SESSION_VERSION` by `1` in `.env` / OpenBao and restart `api-gateway` (and `factory-control` in dev).
3. **API key & signing keys:** Generate fresh random 32+ char values for `OWNER_API_KEY`, `AUTH_SIGNING_KEY`, and `WEBHOOK_SIGNING_SECRET` (never reuse `OWNER_API_KEY` for webhook signing).
4. **Database password:** Change the password inside PostgreSQL (`ALTER USER ...`), update `POSTGRES_PASSWORD` and `DATABASE_URL` together, then run `docker compose up -d --wait`.

## Verify Configuration Parity

```bash
cargo factory env-sync --check
cargo factory doctor
```

See also [Security & Secrets](../SECURITY_AND_SECRETS.md) and [Configuration](../CONFIGURATION.md).
