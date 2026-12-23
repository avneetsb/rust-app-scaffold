# Tools and Tech Stack (100% Free Open-Source)

| Layer | Component | License | Role |
|-------|-----------|---------|------|
| Language / Runtime | Rust (Edition 2024, MSRV 1.95+), Tokio 1.55 | MIT / Apache-2.0 | Pure-Rust async microservices & libraries |
| HTTP / OpenAPI | Axum 0.8, Tower-HTTP 0.7, utoipa 6.0 | MIT / Apache-2.0 | REST microservices & OpenAPI 3.1 contract |
| ORM / Migrations | SeaORM 2.0, sea-orm-migration 2.0 | MIT / Apache-2.0 | Governed DB schema & queries |
| Database | PostgreSQL 17 + pgvector (+ optional pg_duckdb) | PostgreSQL / MIT | OLTP, vector, partitioned time-series, OLAP views, fast export |
| Cache (Redis RESP3) | Valkey 8 + deadpool-redis 0.23 | BSD-3-Clause / MIT | Pooled Redis-compatible caching |
| Queue / Events | NATS JetStream 2.15 + async-nats 0.53 | Apache-2.0 | Pooled event bus, durable queues, DLQ |
| Secret Manager | OpenBao 2 | MPL-2.0 | Dedicated KVv2 secret store |
| Logging / Metrics | tracing, tracing-appender, metrics, Prometheus exporter | MIT / Apache-2.0 | Non-blocking async JSON logs & metrics |
| ML Flows | `app-ml` + optional `burn` 0.22 feature | MIT / Apache-2.0 | Modular pure-Rust ML pipelines |
| UI & Design System | React 19, Vite 6, Tailwind CSS v4, [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/) | MIT / ISC | Containerized SPA console & design system |
| Ingress | Caddy 2 | Apache-2.0 | Reverse proxy & TLS edge container |
| Egress | Envoy 1.40 | Apache-2.0 | Forward proxy on isolated `internal: true` network |
| Code Intelligence | CodeGraph (`@colbymchenry/codegraph`) | MIT | AST knowledge graph inside `tools` container |
| Project Tracking | Beads (`bd`) | MIT | Task, dependency, log, and decision tracking |
| License / Security | `cargo-deny`, `clippy`, `rustfmt`, `shellcheck`, `yamllint` | MIT / Apache-2.0 | Automated compliance & OSS gates |
