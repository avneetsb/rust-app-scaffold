# Getting Started

Only **Docker Engine + Docker Compose v2** is required on your host machine — zero local Rust or Node installation needed.

## Option A — Zero-Compile Start (Recommended for Solo Operators)

Pull signed multi-arch (`linux/amd64,linux/arm64`) images directly from GitHub Container Registry:

```bash
make up-ghcr
# Or pin a specific release tag:
APP_VERSION=v1.0.0 make up-ghcr
```

## Option B — Local Build & Developer Bootstrap

```bash
# 1. Optional: rename monorepo and microservices before first start
./scripts/init-project.sh --project my-app --api orders-api --worker jobs-worker

# 2. Non-destructively sync .env from .env.example, install hooks, start lean stack
make bootstrap

# 3. Ensure local branch-protection hooks are installed (pre-commit + pre-push)
make install-hooks
```

## Optional Runtime Profiles & Overlays

```bash
make up-obs           # Prometheus, Grafana, Tempo OTLP & Alertmanager
make up-llm           # Local Ollama LLM inference (--profile llm)
make up-studio        # Interactive Factory Studio control plane (127.0.0.1:3099)
make up-prod-tailnet  # Production overlay with private Tailscale HTTPS
make up-prod-public   # Production overlay with public Let's Encrypt TLS
```

## Dark-Mode PWA Console

Open `http://127.0.0.1:8080/` and sign in with `OWNER_USERNAME` and `OWNER_PASSWORD` from `.env`:

- Defaults to **dark mode** (with anti-FOUC script and `localStorage` persistence).
- Installable as a Progressive Web App (`/manifest.webmanifest`, `/sw.js` safely bypasses `/api/*`).
- Tabs include **Overview**, **Items** (CRUD + CSV/JSON/NDJSON export + 30-day Trash Bin restore + Audit Log), **ML Flows**, **API & Metrics**, **Design System**, **Factory Studio**, and throwaway **Scaffold Demo** (remove cleanly with `./scripts/remove-demo.sh --apply`).
