# Tools and Tech Stack (100% Free Open-Source)

## Component Inventory

| Layer | Component | License | Role |
|-------|-----------|---------|------|
| Language / Runtime | Rust `1.100.1` (Edition 2024), Tokio 1.55 | MIT / Apache-2.0 | Pure-Rust async microservices & 23 workspace crates |
| HTTP / OpenAPI | Axum 0.8, Tower-HTTP 0.6+, utoipa | MIT / Apache-2.0 | 6 thin REST microservices & OpenAPI 3.1 contracts |
| Auth & Crypto | `app-auth` (Argon2id, HMAC session cookies, CSRF) | MIT / Apache-2.0 | Zero-container single-owner auth on all `/api/*` |
| Jobs & Scheduler | `app-jobs` (`FOR UPDATE SKIP LOCKED`, cron/interval) | MIT / Apache-2.0 | Durable background jobs, retention pruning & trash purge |
| Audit & Portable I/O | `app-audit` (`m0006` audit + 30-day trash), `app-io` | MIT / Apache-2.0 | Immutable mutation logs, soft-delete restore, CSV/JSON/NDJSON |
| Webhooks & LLM | `app-webhooks` (HMAC-SHA256), `app-llm` (Ollama/OpenAI/Anthropic) | MIT / Apache-2.0 | Replay-safe webhooks & pooled resilient LLM port |
| Storage & Notify | `app-storage` (`LocalFsBlobStore`), `app-notify` (ntfy/webhook) | MIT / Apache-2.0 | Zero-container blob storage & personal alerts |
| Resilience | `app-resilience` (`RateLimiter`, `CircuitBreaker`, idempotency) | MIT / Apache-2.0 | Brute-force & downstream protection |
| ORM / Migrations | SeaORM 2.0, sea-orm-migration 2.0 (`m0001..m0006`) | MIT / Apache-2.0 | Governed DB schema, transactions & migration safety lint |
| Database | PostgreSQL 17 + pgvector | PostgreSQL / MIT | OLTP, vector, partitioned time-series, OLAP views, fast export |
| Cache (Redis RESP3) | Valkey 8 + deadpool-redis 0.23 | BSD-3-Clause / MIT | Pooled Redis-compatible caching with TTL/jitter/1 MiB caps |
| Queue / Events | NATS JetStream 2.15 + async-nats 0.53 | Apache-2.0 | Pooled event bus, durable queues, automatic `dlq.*`, backpressure NAK |
| Secret Manager | OpenBao | MPL-2.0 | Dedicated KVv2 secret store hydrated across all services |
| Observability (`--profile obs`) | Prometheus, Alertmanager, Grafana OSS, Tempo OTLP | Apache-2.0 / AGPLv3 | Metrics, alert forwarding, dashboards & distributed tracing |
| Local LLM (`--profile llm`) | Ollama | MIT | Optional local agentic model inference |
| Factory Studio (`--profile studio`) | `services/factory-control` (localhost-only, non-prod) | MIT / Apache-2.0 | Blueprints, AI Spec Drafter, Time Machine, self-heal UI |
| ML Flows | `app-ml` + `burn` 0.22 (`BurnLinearEmbedder`) | MIT / Apache-2.0 | Modular pure-Rust ML pipelines |
| UI & Design System | React 19, Vite 6, Tailwind CSS v4, [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/) | MIT / ISC | Containerized dark-mode SPA console & offline PWA shell |
| Ingress / Egress / Prod | Caddy 2 + Envoy 1.40 + Tailscale (opt-in) | Apache-2.0 / BSD-3 | Reverse proxy, HTTPS allowlist egress & Auto-TLS/Tailnet prod |
| Factory CLI & Fitness | `crates/xtask` (`cargo factory`, 14-tool MCP), `crates/arch-tests` (30 tests) | MIT / Apache-2.0 | Spec compiler, AST Context v3, Verifier v3, PR-native `tx` |
| Supply Chain & Releases | GHCR multi-arch (`amd64`/`arm64`), Trivy SARIF, SPDX SBOM, SLSA, Cosign | Apache-2.0 / MIT | Signed container packages & zero-bypass GitHub Rulesets |
| Code Intelligence & PM | CodeGraph (`@colbymchenry/codegraph`), Beads (`bd`) | MIT | AST knowledge graph & durable task tracking |
| License / Security / Docs | `cargo-deny`, `clippy`, `rustfmt`, `shellcheck`, `yamllint`, `hadolint`, `check-docs.sh` | MIT / Apache-2.0 | Automated compliance, OSS & Mermaid gates |
