# Enterprise Pure-Rust Application Scaffold

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust Edition 2024](https://img.shields.io/badge/rust-2024%20(MSRV%201.95+)-orange.svg)](rust-toolchain.toml)
[![100% Free OSS](https://img.shields.io/badge/dependencies-100%25%20Free%20OSS-success.svg)](deny.toml)
[![Containerized](https://img.shields.io/badge/runtime-Docker%20Compose%20Only-2496ED.svg)](compose.yaml)
[![OpenAPI 3.1](https://img.shields.io/badge/OpenAPI-3.1-6BA539.svg)](docs/API.md)

A **purely containerized, 100% free open-source, libraries-first Rust monorepo** for building production enterprise systems with built-in microservices, enforced connection pooling, machine learning flows, dedicated secret management, event streaming, hybrid single-machine database, Redis-compatible caching, isolated ingress/egress proxies, **automatic Prometheus + Grafana + Alertmanager observability**, **OpenTelemetry distributed tracing (Grafana Tempo)**, a complete **`shadcn/ui` + AllShadcn UI Console**, a **throwaway end-to-end `Scaffold Demo` service**, **CodeGraph** code intelligence, **Beads** project management, and **18-stage multi-agent lifecycle enforcement**.

---

## Architecture Overview

```mermaid
flowchart LR
  User --> Ingress["Caddy 2 Ingress (:8080)"]
  Ingress --> UI["ui (React 19 + shadcn/ui)"]
  Ingress --> API["api-gateway (Axum + OpenAPI 3.1)"]
  Ingress --> ML["ml-service (Pure-Rust ML)"]
  Ingress --> Demo["scaffold-demo (Throwaway E2E)"]
  Ingress --> Grafana["Grafana OSS (/grafana/)"]

  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Redis["Valkey 8 (Redis RESP3)"]
  API --> NATS["NATS JetStream"]
  API --> OpenBao["OpenBao (KVv2 Secrets)"]

  Demo --> DB
  Demo --> Redis
  Demo --> NATS
  Demo --> OpenBao

  NATS --> Worker["event-worker (Batched WritePool)"]
  Worker --> DB

  API -. "OTLP Traces" .-> Tempo["Grafana Tempo"]
  ML -. "OTLP Traces" .-> Tempo
  Demo -. "OTLP Traces" .-> Tempo
  Worker -. "OTLP Traces" .-> Tempo

  Prom["Prometheus"] --> API
  Prom --> ML
  Prom --> Worker
  Prom --> Demo
  Prom --> Alert["Alertmanager"]
  Grafana --> Prom
  Grafana --> Tempo
  Grafana --> Alert

  API --> Egress["Envoy 1.40 Egress Proxy"]
  ML --> Egress
```

## Quick Start (Zero Host Toolchain Dependency)

Only **Docker Engine + Docker Compose v2** is required on the host machine.

```bash
# 1. (Optional) Customize your monorepo and microservice names before launching
./scripts/init-project.sh \
  --project acme-platform \
  --api orders-api \
  --worker billing-worker \
  --ml recs-ml \
  --migrator schema-migrator \
  --ui web-console

# 2. Bootstrap and start the complete containerized stack
make bootstrap

# 3. Run every architecture, docs, lifecycle, lint, OSS license, and test gate
make check
```

## Live Endpoints (All Routed via Caddy Ingress)

| Surface | URL |
|---------|-----|
| **UI Console (Overview, Items, ML, API, Design System, Scaffold Demo)** | `http://127.0.0.1:8080/` |
| **Grafana Dashboards & Tempo Traces** | `http://127.0.0.1:8080/grafana/` |
| **Prometheus Metrics & Rules** | `http://127.0.0.1:8080/prometheus/` |
| **Alertmanager (Provisional Demo Alerts)** | `http://127.0.0.1:8080/alerts/` |
| **API Gateway Health / Readiness / Metrics** | `http://127.0.0.1:8080/healthz`, `/readyz`, `/metrics` |
| **OpenAPI 3.1 Specs** | `/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json` |

## Feature Matrix

| Requirement | Implementation |
|-------------|----------------|
| **Pure Rust, Zero Host Deps** | Edition 2024 workspace, MSRV 1.95+, multi-stage Dockerfiles + `compose.tools.yaml` |
| **Libraries-First Monorepo** | 12 reusable `crates/*` foundation libraries + 5 thin `services/*` microservices |
| **Enforced Connection Pooling** | `crates/app-pools` owns DB, Redis/Valkey, HTTP, NATS, Async Semaphore, Batched `WritePool`, and `LogPoolGuard` |
| **Hybrid Single-Machine DB** | PostgreSQL 17 + `pgvector 1.0.0` + partitioned time-series + BRIN + OLAP materialized view + `export.sh` |
| **Redis-Compatible Cache** | Valkey 8 (`BSD-3-Clause`, RESP3 drop-in behind DNS `redis:6379`) |
| **Dedicated Secret Manager** | OpenBao KVv2 (`MPL-2.0`) via `app-secrets` + redacted `SecretString` |
| **Queue / Event Management** | NATS JetStream (`Apache-2.0`) via `app-events` with durable consumers & `dlq.*` subjects |
| **ML Flows** | Modular `app-ml` trait registry + cosine similarity + optional `--features burn` (`burn 0.22`) |
| **Monitoring & Alerting** | Prometheus + Alertmanager (provisional + interactive demo alert) + auto-provisioned Grafana dashboards |
| **Distributed Tracing** | OpenTelemetry OTLP exporter (`app-telemetry`) → Grafana Tempo + correlation IDs in logs/headers |
| **Auto API Dashboarding** | `app_http::observe_router` emits route-level counters, latency histograms & in-flight gauges automatically |
| **UI & Design System** | React 19 + Vite 6 + Tailwind v4 + [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/) |
| **Throwaway E2E Demo** | **`Scaffold Demo`** (`services/scaffold-demo`) — remove cleanly via `./scripts/remove-demo.sh` |
| **Dynamic Naming** | `PROJECT_NAME` + `<SERVICE>_NAME` propagate to containers, images, networks, logs, OpenAPI & UI |
| **Multi-Agent Lifecycle** | `AGENTS.md`, `CLAUDE.md`, `.github/copilot-instructions.md`, `.pi/rules.md`, `.codex/instructions.md`, `.antigravity/rules.md` |
| **Code Intelligence & PM** | CodeGraph (`make codegraph-init`) + Beads (`make beads-ready`) inside `tools` container |

## Removing the Throwaway `Scaffold Demo`

When transitioning from scaffold exploration to your production product:

```bash
./scripts/remove-demo.sh
```

See [docs/SCAFFOLD_DEMO.md](docs/SCAFFOLD_DEMO.md) for the exact checklist.

## Documentation Hub

Explore the complete documentation suite in [docs/README.md](docs/README.md), including:
- [Observability, Tracing & Alerting](docs/OBSERVABILITY.md)
- [Security, Rust, UI, Docker & Secrets Standards](docs/SECURITY_AND_SECRETS.md)
- [Scaffold Demo Guide](docs/SCAFFOLD_DEMO.md)
- [18-Stage Agentic Lifecycle](docs/lifecycle/AGENTIC_LIFECYCLE.md)
- [Architecture Decision Records (ADRs)](docs/adr/README.md) · [RFCs](docs/rfc/README.md) · [Specs](docs/spec/README.md) · [Wiki](docs/wiki/README.md)

## License & Citation

Dual-licensed under **MIT OR Apache-2.0** ([LICENSE](LICENSE)). Cite using [CITATION.cff](CITATION.cff).
