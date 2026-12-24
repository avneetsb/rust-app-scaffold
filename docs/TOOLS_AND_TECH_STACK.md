# Tools and Tech Stack (100% Free Open-Source)

## Component Inventory

| Layer | Component | License | Role |
|-------|-----------|---------|------|
| Language / Runtime | Rust (Edition 2024, MSRV 1.95+), Tokio 1.55 | MIT / Apache-2.0 | Pure-Rust async microservices & libraries |
| HTTP / OpenAPI | Axum 0.8, Tower-HTTP 0.7, utoipa 6.0 | MIT / Apache-2.0 | REST microservices & OpenAPI 3.1 contract |
| Auth & Crypto | `app-auth` (Argon2id, HMAC session cookies) | MIT / Apache-2.0 | Zero-container single-owner auth on all `/api/*` |
| Jobs & Scheduler | `app-jobs` (`FOR UPDATE SKIP LOCKED`, cron/interval) | MIT / Apache-2.0 | Durable background jobs with stale-lock recovery |
| Storage & Notify | `app-storage` (`LocalFsBlobStore`), `app-notify` (ntfy/webhook) | MIT / Apache-2.0 | Zero-container blob storage & personal alerts |
| Resilience | `app-resilience` (`RateLimiter`, `CircuitBreaker`, idempotency) | MIT / Apache-2.0 | Brute-force & downstream protection |
| ORM / Migrations | SeaORM 2.0, sea-orm-migration 2.0 | MIT / Apache-2.0 | Governed DB schema, transactions & queries |
| Database | PostgreSQL 17 + pgvector | PostgreSQL / MIT | OLTP, vector, partitioned time-series, OLAP views, fast export |
| Cache (Redis RESP3) | Valkey 8 + deadpool-redis 0.23 | BSD-3-Clause / MIT | Pooled Redis-compatible caching |
| Queue / Events | NATS JetStream 2.15 + async-nats 0.53 | Apache-2.0 | Pooled event bus, durable queues, automatic `dlq.*` |
| Secret Manager | OpenBao | MPL-2.0 | Dedicated KVv2 secret store |
| Observability (`--profile obs`) | Prometheus, Alertmanager, Grafana OSS, Tempo OTLP | Apache-2.0 / AGPLv3 | Metrics, alerts, dashboards & distributed tracing |
| Local LLM (`--profile llm`) | Ollama | MIT | Optional local agentic model inference |
| ML Flows | `app-ml` + optional `burn` 0.22 feature | MIT / Apache-2.0 | Modular pure-Rust ML pipelines |
| UI & Design System | React 19, Vite 6, Tailwind CSS v4, [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/) | MIT / ISC | Containerized SPA console & Factory Studio |
| Ingress / Egress | Caddy 2 + Envoy 1.40 | Apache-2.0 | Reverse proxy & strict allowlist forward proxy |
| Factory CLI & Fitness | `crates/xtask` (`cargo factory`), `crates/arch-tests` | MIT / Apache-2.0 | Deterministic scaffolding, `env-sync`, codegen & DAG checks |
| Code Intelligence & PM | CodeGraph (`@colbymchenry/codegraph`), Beads (`bd`) | MIT | AST knowledge graph & durable task tracking |
| License / Security / Docs | `cargo-deny`, `clippy`, `rustfmt`, `shellcheck`, `yamllint`, `check-docs.sh` | MIT / Apache-2.0 | Automated compliance, OSS & Mermaid gates |
