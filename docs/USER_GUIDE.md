# User Guide

Interact exclusively through the **Caddy ingress container** (`http://127.0.0.1:8080` by default) or your production TLS/Tailscale endpoint.

## Fast Start & Deployment Options

- **Zero-Compile Start (`make up-ghcr`):** Pulls signed multi-arch (`amd64`/`arm64`) images from `ghcr.io` using `compose.ghcr.yaml`.
- **Local Build Start (`make bootstrap`):** Syncs `.env` non-destructively from `.env.example`, installs hooks, and builds locally.
- **Hardened Production (`make up-prod-tailnet` / `make up-prod-public`):** Enables `APP_ENV=production`, `read_only` containers, CPU/memory limits, and private Tailscale HTTPS or public Let's Encrypt TLS.
- **Zero-Downtime Updates:** Run `./scripts/deploy-solo.sh --prod --pull --version v1.0.0` (automatic `:rollback` image tags + health gate).
- **Backup Integrity Check:** Run `make restore-drill` to prove backups restore cleanly inside an ephemeral `tmpfs` PostgreSQL instance.
- **Multi-App Cloning:** Run `make new-app-instance ARGS='--name app2 --dest ../app2'` to spin up an isolated personal app.

## UI Console Tabs (`http://127.0.0.1:8080/`)

- **UI Theme & PWA:** Defaults to **dark mode** (anti-FOUC script + `localStorage`). Includes installable PWA manifest & safe service worker (`/sw.js`) that explicitly bypasses `/api/*` and shows an offline banner.
- **Owner Sign-In:** Protects every `/api/*` workflow via `app-auth` session cookie. Use `OWNER_USERNAME` and `OWNER_PASSWORD` from `.env`.
- **Overview & Platform Meta:** Displays dynamic monorepo/service naming and live readiness probes.
- **Items (CRUD, Export, Trash Bin & Audit Log):**
  - Full CRUD over PostgreSQL OLTP with Valkey cache warming and JetStream events.
  - One-click **CSV / JSON / NDJSON** export buttons (`GET /api/v1/items/export`, up to 10,000 rows).
  - **Trash Bin** card displaying 30-day soft-deleted snapshots with one-click **Restore**.
  - **Recent Audit Log** table showing immutable mutation and restore records.
- **ML Flows:** Embedding generation and cosine similarity via `ml-service`.
- **API Explorer:** Links to live OpenAPI 3.1 specs (`/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json`).
- **Design System:** Light/dark theme showcase of `shadcn/ui` + AllShadcn primitives.
- **Factory Studio (`make up-studio`):** Interactive Blueprint Gallery, **Plain-English AI Spec Drafter** (`app-llm` with deterministic offline fallback), live file preview/apply (`FACTORY_ALLOW_WRITE=true`), Time Machine snapshots/backups/worktrees, plain-English health incidents, safe self-heal buttons, and redacted integrations overview. Gracefully falls back offline when `factory-control` is stopped.
- **Scaffold Demo:** Throwaway 7-step E2E verifier, background/cron job manager, and demo alert toggle.

## Core HTTP Endpoints

- **Health & Readiness (Public):** `GET /healthz`, `GET /readyz`, `GET /openapi*.json`
- **Auth:** `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`, `GET /api/v1/auth/me`
- **Items, Export, Audit & Trash:** `GET/POST /api/v1/items`, `GET/PUT/DELETE /api/v1/items/{id}`, `GET /api/v1/items/export`, `GET /api/v1/audit`, `GET /api/v1/trash`, `POST /api/v1/trash/{id}/restore`
- **Webhooks & Alerts:** `POST /api/v1/webhooks/verify`, `POST /api/v1/alerts/webhook`
- **ML Service API (via `/ml`):** `GET /ml/api/v1/models`, `POST /ml/api/v1/embed`, `POST /ml/api/v1/similarity`
- **Observability (with `make up-obs`):** `/grafana/`, `/prometheus/`, `/alerts/`, `/metrics`
