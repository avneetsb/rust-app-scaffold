# Installation

## Host Requirements

- **Only Docker Engine + Docker Compose v2** is required on the host machine. No Rust, Node, Go, Python, PostgreSQL, Redis, NATS, CodeGraph, or Beads installation is needed on the host.

## Quick Setup Steps

1. **(Optional) Rename monorepo & microservices:**
   ```bash
   ./scripts/init-project.sh --project my-app --api my-api --demo my-demo
   ```
2. **Bootstrap (non-destructively syncs `.env` from `.env.example` and starts lean stack):**
   ```bash
   make bootstrap
   ```
3. **(Optional) Start Observability or Local LLM Profiles:**
   ```bash
   make up-obs   # Prometheus + Alertmanager + Tempo + Grafana
   make up-llm   # Ollama local inference container
   ```
4. **(Optional) Initialize developer tools inside the `tools` container:**
   - `make codegraph-init`
   - `make beads-prime`
5. **Verify ingress health:**
   ```bash
   curl http://127.0.0.1:8080/healthz
   ```

## Default Local Credentials

Inspect `.env` (synced from `.env.example`) for `OWNER_USERNAME` and `OWNER_PASSWORD` (used to sign in at `http://127.0.0.1:8080/`). Change all 5 dev secrets before running with `APP_ENV=production`.
