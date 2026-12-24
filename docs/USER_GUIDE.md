# User Guide

Interact exclusively through the **Caddy ingress container** (`http://127.0.0.1:8080` by default):

## UI Console Tabs (`http://127.0.0.1:8080/`)

- **UI Theme:** Defaults to **dark mode** (with an inline anti-FOUC script and `localStorage` persistence). Toggle between dark and light anytime from the top header bar or the **Design System** tab.
- **Owner Sign-In:** Protects every `/api/*` workflow via `app-auth` session cookie. Use `OWNER_USERNAME` and `OWNER_PASSWORD` from `.env`.
- **Overview & Platform Meta:** Displays dynamic monorepo/service naming and live readiness probes.
- **Items:** Full CRUD over PostgreSQL OLTP with Valkey cache warming and JetStream events.
- **ML Flows:** Embedding generation and cosine similarity via `ml-service`.
- **API Explorer:** Links to live OpenAPI 3.1 specs (`/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json`).
- **Design System:** Light/dark theme showcase of `shadcn/ui` + AllShadcn primitives.
- **Factory Studio:** Solo operator view for context, checks, backups, and harness profiles.
- **Scaffold Demo:** Throwaway 7-step E2E verifier, background/cron job manager, and demo alert toggle.

## Core HTTP Endpoints

- **Health & Readiness (Public):** `GET /healthz`, `GET /readyz`, `GET /metrics`
- **Auth:** `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`, `GET /api/v1/auth/me`
- **Items API:** `GET/POST /api/v1/items`, `GET/DELETE /api/v1/items/{id}`
- **ML Service API (via `/ml`):** `GET /ml/api/v1/models`, `POST /ml/api/v1/embed`, `POST /ml/api/v1/similarity`
- **OpenAPI 3.1 Specs:** `GET /openapi.json`, `GET /openapi/ml.json`, `GET /openapi/demo.json`
- **Observability (with `make up-obs`):** `/grafana/`, `/prometheus/`, `/alerts/`
