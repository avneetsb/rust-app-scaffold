# Getting Started

Only **Docker Engine + Docker Compose v2** is required on the host machine — zero local Rust, Node, PostgreSQL, Redis, NATS, or linter toolchains needed.

## Bootstrap Flow

```mermaid
flowchart LR
  Clone["git clone repo"] --> Rename["Optional: ./scripts/init-project.sh"]
  Rename --> Boot["make bootstrap (syncs .env + installs git hooks)"]
  Boot --> Lean["Lean Stack (ingress, egress, db, redis, nats, openbao, services, ui)"]
  Lean --> Obs["Optional: make up-obs (Prometheus/Grafana/Tempo/Alertmanager)"]
  Lean --> Llm["Optional: make up-llm (Ollama local inference)"]
```

## Quick Start Commands

```bash
# 1. Optional: rename monorepo and microservices
./scripts/init-project.sh --project acme --api orders-api --demo acme-demo

# 2. Non-destructively sync .env, enable pre-commit hook, and launch lean stack
make bootstrap

# 3. Optional profiles
make up-obs   # http://127.0.0.1:8080/grafana/
make up-llm   # http://127.0.0.1:11434/

# 4. Run all quality, security, docs, and test gates
make check
```

## Default UI Theme & Sign-In

- The React 19 + `shadcn/ui` Console at `http://127.0.0.1:8080/` **defaults to dark mode** (anti-FOUC inline script + `localStorage` persistence; toggle anytime in the header or Design System tab).
- All `/api/*` endpoints enforce `app-auth`. Sign in using `OWNER_USERNAME` and `OWNER_PASSWORD` from your local `.env` (or pass `X-API-Key: $OWNER_API_KEY`).

## Live Endpoints

| Surface | URL | Profile |
|---------|-----|---------|
| UI Console | `http://127.0.0.1:8080/` | Lean |
| Health / Readiness / Metrics | `/healthz`, `/readyz`, `/metrics` | Lean |
| OpenAPI 3.1 Specs | `/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json` | Lean |
| Grafana / Prometheus / Alertmanager | `/grafana/`, `/prometheus/`, `/alerts/` | `--profile obs` |
| Ollama Local LLM | `http://127.0.0.1:11434/` | `--profile llm` |

See [[Architecture Overview|architecture-overview]] next.
