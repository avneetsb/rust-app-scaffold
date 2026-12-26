# 06 — Multi-App Host & Remote Access

Run multiple independent personal applications cleanly on one machine or VPS, with private Tailscale HTTPS or automatic Let's Encrypt TLS.

## 1. Clone an Isolated App Instance

```bash
./scripts/new-app-instance.sh \
  --name ledger-app \
  --dest ../ledger-app \
  --http-port 8090 \
  --https-port 8453 \
  --studio-port 3199 \
  --strip-demo
```

Each cloned instance gets its own `PROJECT_NAME`, Docker network, volumes, Beads config, non-conflicting host ports, and zero leftover `scaffold-demo` files when `--strip-demo` is passed.

## 2. Choose Your Remote Access Profile

| Mode | Command | Router Ports | Best For |
|------|---------|--------------|----------|
| **Private Tailnet HTTPS** | `make up-prod-tailnet` | Zero open ports | Personal phone/laptop access anywhere over Tailscale |
| **Public Auto-TLS** | `make up-prod-public` | `80`, `443` | Custom domain with automatic Let's Encrypt + HSTS |

For **Tailnet**: set `TS_HOSTNAME` and `TS_AUTHKEY` in `.env` (uses `infra/prod/tailscale-serve.json`).  
For **Public**: set `PUBLIC_DOMAIN` and `ACME_EMAIL` in `.env` (uses `infra/ingress/Caddyfile.prod` — strips `/demo/` and `/studio-api/`, gates `/metrics`, `/prometheus/*`, and `/alerts/*` behind `forward_auth`).

## 3. Single-Machine Resource & Pool Budgeting

- **Lean default:** Keep `--profile obs`, `--profile llm`, and `--profile studio` stopped when idle to save RAM/VRAM for local LLM inference.
- **PostgreSQL connection budget:** Default `DB_POOL_MAX_CONNECTIONS=16` (hard cap `<= 64` in `AppConfig::validate()`) protects single-machine `max_connections=100` across services and multiple app instances.
- **Production limits:** `compose.prod.yaml` enforces explicit CPU and memory caps on all core, opt-in `obs`, and ingress containers, plus `shm_size: 256mb` on `db`.

See also [Production Operations](../PRODUCTION_OPS.md) and [Configuration](../CONFIGURATION.md).
