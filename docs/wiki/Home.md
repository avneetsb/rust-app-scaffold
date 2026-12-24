# Rust App Scaffold Wiki

Welcome to the official documentation wiki for **Enterprise Pure-Rust Application Scaffold (Solo Autonomous Software Factory)** — a purely containerized, 100% free open-source, libraries-first Rust monorepo built for solo operators and autonomous AI coding agents.

## Platform Architecture

```mermaid
flowchart LR
  User["Solo Operator (Dark-Mode UI)"] --> Ingress["Caddy 2 Ingress (:8080)"]
  Ingress --> UI["ui (React 19 + shadcn/ui)"]
  Ingress --> API["api-gateway (Axum + app-auth + OpenAPI 3.1)"]
  Ingress --> ML["ml-service (Pure-Rust ML)"]
  Ingress --> Demo["scaffold-demo (Throwaway E2E + app-jobs)"]
  Ingress -. "profile: obs" .-> Grafana["Grafana OSS (/grafana/)"]
  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Redis["Valkey 8 (TTL + Jitter Cache)"]
  API --> NATS["NATS JetStream + DLQ"]
  API --> OpenBao["OpenBao (KVv2 Secrets)"]
  NATS --> Worker["event-worker (Batched WritePool)"]
  Worker --> DB
```

## Wiki Navigation

| Page | Covers |
|------|--------|
| [[Getting Started\|Getting-Started]] | Zero-host Docker setup, dynamic naming, dark-mode UI default, profiles |
| [[Architecture Overview\|architecture-overview]] | Crate layering DAG, hexagonal boundaries, isolated network topology |
| [[Engineering Guidelines & Pitfalls\|Engineering-Guidelines-and-Pitfalls]] | All 10 pitfall areas (caching, pooling, DB, config drift, testing, perf) & automated gates |
| [[Security, Secrets & Docker\|Security-Secrets-and-Docker]] | `app-auth`, OpenBao KVv2, container hardening, 1-click encrypted backups |
| [[Observability & Background Jobs\|Observability-and-Background-Jobs]] | `--profile obs` (Prometheus/Grafana/Tempo/Alertmanager) and `app-jobs` state machine |
| [[Software Factory & Lifecycle\|Software-Factory-and-Lifecycle]] | 18-stage lifecycle, risk tiers, `cargo factory`, CodeGraph, Beads, docs-freshness hook |
| [[CI/CD & Operations\|CI-CD-and-Operations]] | GitHub Actions (`CI`, `Security`, `Wiki Sync`, `Release`), Dependabot, troubleshooting |

## Quick Links

- [Repository on GitHub](https://github.com/avneetsb/rust-app-scaffold)
- [MIT / Apache-2.0 License](https://github.com/avneetsb/rust-app-scaffold/blob/main/LICENSE)
- [Canonical Agent Rules (`AGENTS.md`)](https://github.com/avneetsb/rust-app-scaffold/blob/main/AGENTS.md)
