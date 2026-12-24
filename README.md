# Enterprise Pure-Rust Application Scaffold (Solo Autonomous Software Factory)

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust Edition 2024](https://img.shields.io/badge/rust-2024%20(MSRV%201.95+)-orange.svg)](rust-toolchain.toml)
[![100% Free OSS](https://img.shields.io/badge/dependencies-100%25%20Free%20OSS-success.svg)](deny.toml)
[![Containerized](https://img.shields.io/badge/runtime-Docker%20Compose%20Only-2496ED.svg)](compose.yaml)
[![OpenAPI 3.1](https://img.shields.io/badge/OpenAPI-3.1-6BA539.svg)](docs/API.md)

A **purely containerized, 100% free open-source, libraries-first Rust monorepo** built for a **solo operator running an autonomous Software Factory**. Describe outcomes in plain English and let local or low-cost coding agents (Pi, Codex, Claude Code, Antigravity, GitHub Copilot, DeepSeek Harness, OpenHands) ship tested, authenticated, observable, durable, well-documented microservices backed by a strict hexagonal architecture and automated quality gates.

---

## Architecture Overview

```mermaid
flowchart LR
  User["Solo Operator (Browser / API)"] --> Ingress["Caddy 2 Ingress (:8080)"]
  Ingress --> UI["ui (React 19 + shadcn/ui + Factory Studio)"]
  Ingress --> API["api-gateway (Axum + app-auth + OpenAPI 3.1)"]
  Ingress --> ML["ml-service (Pure-Rust ML + app-auth)"]
  Ingress --> Demo["scaffold-demo (Throwaway E2E + app-jobs)"]
  Ingress -. "profile: obs" .-> Grafana["Grafana OSS (/grafana/)"]

  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Redis["Valkey 8 (Redis RESP3)"]
  API --> NATS["NATS JetStream"]
  API --> OpenBao["OpenBao (KVv2 Secrets)"]
  API --> Blobs["blobs_data Volume (app-storage)"]

  Demo --> DB
  Demo --> Redis
  Demo --> NATS
  Demo --> OpenBao
  Demo --> Blobs

  NATS --> Worker["event-worker (Batched WritePool + DLQ)"]
  Worker --> DB

  API -. "OTLP when obs enabled" .-> Tempo["Grafana Tempo"]
  ML -. "OTLP when obs enabled" .-> Tempo
  Demo -. "OTLP when obs enabled" .-> Tempo
  Worker -. "OTLP when obs enabled" .-> Tempo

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
  --ui web-console \
  --demo acme-demo

# 2. Bootstrap (non-destructively syncs .env from .env.example) and start lean stack
make bootstrap

# 3. Optional profiles: observability (Prometheus/Grafana/Tempo/Alertmanager) or local LLM (Ollama)
make up-obs
make up-llm

# 4. Run every architecture, docs, Mermaid, lifecycle, lint, OSS license, and test gate
make check
```

## Live Endpoints (All Routed via Caddy Ingress)

| Surface | URL | Profile |
|---------|-----|---------|
| **UI Console (Overview, Items, ML, API, Design System, Factory Studio, Scaffold Demo)** | `http://127.0.0.1:8080/` | Lean (Default) |
| **API Gateway Health / Readiness / Metrics** | `http://127.0.0.1:8080/healthz`, `/readyz`, `/metrics` | Lean (Default) |
| **OpenAPI 3.1 Specs** | `/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json` | Lean (Default) |
| **Grafana Dashboards & Tempo Traces** | `http://127.0.0.1:8080/grafana/` | `--profile obs` |
| **Prometheus Metrics & Rules** | `http://127.0.0.1:8080/prometheus/` | `--profile obs` |
| **Alertmanager (Provisional Demo Alerts)** | `http://127.0.0.1:8080/alerts/` | `--profile obs` |
| **Local LLM Inference (Ollama)** | `http://127.0.0.1:11434/` | `--profile llm` |

## Feature Matrix

| Requirement | Implementation |
|-------------|----------------|
| **Pure Rust, Zero Host Deps** | Edition 2024 workspace, MSRV 1.95+, multi-stage non-root Dockerfiles + `compose.tools.yaml` |
| **Libraries-First Monorepo** | 18 reusable `crates/*` foundation crates + `xtask` (`cargo factory`) + `arch-tests` + 5 thin `services/*` |
| **Enforced Connection Pooling** | `crates/app-pools` owns DB (startup retry), Redis/Valkey, HTTP (`no_proxy`), NATS (startup retry), Async Semaphore, Batched `WritePool`, and `LogPoolGuard` |
| **Hybrid Single-Machine DB** | PostgreSQL 17 + `pgvector 1.0.0` + partitioned time-series + BRIN + OLAP materialized view + transactional batch inserts + `export.sh` |
| **Authentication & Security** | `app-auth` (Argon2id owner session + API key enforced on all `/api/*` in all envs), `app-resilience` login rate limiter, security headers, 2 MiB body limit |
| **Background & Scheduled Jobs** | `app-jobs` (SeaORM persistent jobs, interval/cron, cancellation, retries, stale-lock recovery, graceful shutdown) |
| **Blob Storage & Notifications** | `app-storage` (`BlobStore` / `LocalFsBlobStore` on `blobs_data`) + `app-notify` (optional ntfy/HMAC webhook alerts) |
| **Solo Factory Automation** | `cargo factory` (`context`, `env-sync`, `openapi-export`, `codegen-ts`, `scaffold-job`, `scaffold-entity`, `verify`, `doctor`), `.agent/cards/*.md`, `scripts/policy-proxy.sh` |
| **1-Click Backup & Restore** | `scripts/backup.sh` & `scripts/restore.sh` (PostgreSQL `pg_dump` + `blobs_data` volume + optional AES-256 encryption) |
| **Redis-Compatible Cache** | Valkey 8 (`BSD-3-Clause`, RESP3 drop-in behind DNS `redis:6379`) |
| **Dedicated Secret Manager** | OpenBao KVv2 (`MPL-2.0`) via `app-secrets` + redacted `SecretString` + production dev-secret rejection |
| **Queue / Event Management** | NATS JetStream (`Apache-2.0`) via `app-events` with durable consumers & automatic `dlq.*` dead-letter routing |
| **ML Flows** | Modular `app-ml` trait registry + cosine similarity + optional `--features burn` |
| **Observability (Opt-In `obs`)** | Prometheus + Alertmanager + Grafana OSS + Tempo OTLP (`app-telemetry`) + `app_http::observe_router` |
| **UI & Design System** | React 19 + Vite 6 + Tailwind v4 + [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/) + generated TS contracts (`ui/src/generated/*.d.ts`) |
| **Throwaway E2E Demo** | **`Scaffold Demo`** (`services/scaffold-demo`) — remove cleanly via `./scripts/remove-demo.sh --apply` |
| **Dynamic Naming** | `PROJECT_NAME` + `<SERVICE>_NAME` propagate to containers, images, networks, logs, OpenAPI & UI |
| **Multi-Agent Lifecycle** | `AGENTS.md`, `CLAUDE.md`, `.github/copilot-instructions.md`, `.pi/rules.md`, `.codex/instructions.md`, `.antigravity/rules.md`, `.harnesses/*` |
| **Code Intelligence & PM** | CodeGraph (`make codegraph-init`) + Beads (`make beads-ready`) inside `tools` container |

## Solo Factory Operations

| Command | Purpose |
|---------|---------|
| `make env-sync` | Non-destructively append missing keys from `.env.example` into `.env` |
| `make contracts` | Export OpenAPI 3.1 JSON snapshots and regenerate TypeScript types |
| `make refresh-context` | Refresh `.context/repo-snapshot.md` for low-token agent bootstrapping |
| `make backup` / `make restore ARCHIVE=...` | Snapshot or restore PostgreSQL + `blobs_data` volume |
| `make remove-demo` / `make remove-demo APPLY=1` | Preview or cleanly remove throwaway `Scaffold Demo` |

## Removing the Throwaway `Scaffold Demo`

When transitioning from scaffold exploration to your production product:

```bash
./scripts/remove-demo.sh          # dry-run preview (default)
./scripts/remove-demo.sh --apply  # apply removal across repo
```

See [docs/SCAFFOLD_DEMO.md](docs/SCAFFOLD_DEMO.md) for the exact checklist.

## Documentation Hub

Explore the complete documentation suite in [docs/README.md](docs/README.md), including:
- [Software Factory Guide](docs/factory/SOFTWARE_FACTORY.md) & [Hexagonal Architecture](docs/factory/HEXAGONAL_ARCHITECTURE.md)
- [Observability, Tracing & Alerting](docs/OBSERVABILITY.md)
- [Background Jobs & Scheduler](docs/JOBS_AND_SCHEDULER.md)
- [Security, Rust, UI, Docker & Secrets Standards](docs/SECURITY_AND_SECRETS.md)
- [Scaffold Demo Guide](docs/SCAFFOLD_DEMO.md)
- [18-Stage Agentic Lifecycle](docs/lifecycle/AGENTIC_LIFECYCLE.md)
- [Architecture Decision Records (ADRs)](docs/adr/README.md) · [RFCs](docs/rfc/README.md) · [Specs](docs/spec/README.md) · [Wiki](docs/wiki/README.md)

## License & Citation

Dual-licensed under **MIT OR Apache-2.0** ([LICENSE](LICENSE)). Cite using [CITATION.cff](CITATION.cff).
