# Architecture Overview

Pure-Rust `1.100.1` (Edition 2024) libraries-first monorepo with **23 workspace crates**, **6 thin microservices**, and a **dark-mode React 19 PWA** running behind Caddy 2 ingress and Envoy 1.40 egress on an isolated `internal: true` Docker network.

## Crate Layering DAG & Services

```mermaid
flowchart TB
  subgraph Foundation["Foundation & Domain Layer"]
    Core["app-core (zero-I/O domain)"]
    Cfg["app-config (figment + validation)"]
    Tel["app-telemetry (tracing + OTLP)"]
    Pools["app-pools (sole pool constructor)"]
  end
  subgraph Ports["Platform & Hexagonal Ports"]
    Auth["app-auth (Argon2id + CSRF)"]
    Sec["app-secrets (OpenBao KVv2)"]
    Cache["app-cache (Valkey TTL + jitter)"]
    Events["app-events (NATS JetStream + DLQ)"]
    DB["app-db + app-migrations (m0001..m0006)"]
    Jobs["app-jobs (SKIP LOCKED + cron)"]
    Store["app-storage (LocalFsBlobStore)"]
    Notify["app-notify (ntfy + webhook)"]
    Res["app-resilience (limit + breaker)"]
    ML["app-ml (BurnLinearEmbedder)"]
    LLM["app-llm (Ollama / OpenAI / Anthropic)"]
    IO["app-io (CSV / JSON / NDJSON)"]
    Audit["app-audit (audit_logs + trash_bin)"]
    WH["app-webhooks (HMAC-SHA256)"]
    Http["app-http (observe_router + shutdown)"]
  end
  subgraph Tooling["Factory Tooling & Fitness"]
    Xtask["xtask (cargo factory + 22-tool MCP v3)"]
    Arch["arch-tests (32 executable tests)"]
    Testkit["app-testkit (fakes + fixtures)"]
  end
  subgraph Services["Thin Driving Microservices (no cross-imports)"]
    GW["api-gateway (:3000)"]
    WK["event-worker (:9092)"]
    MLS["ml-service (:3001)"]
    MIG["migrator (one-shot)"]
    FC["factory-control (:3099, --profile studio)"]
    DEMO["scaffold-demo (:3002, throwaway)"]
  end
  Foundation --> Ports --> Services
  Tooling -. "enforces & generates" .-> Services
```

## Non-Negotiable Architectural Rules

- **Strict Hexagonal Boundaries:** Domain → Ports → Adapters → Driving Surfaces; zero cross-imports between `services/*`.
- **Single Pool Constructor:** Only `crates/app-pools` may construct DB, Redis/Valkey, HTTP, NATS, async semaphore, batched `WritePool`, or log guards.
- **Governed Data & Contracts:** SeaORM migrations (`m0001..m0006`) + `cargo factory check-migrations` + OpenAPI 3.1 (`utoipa`) synced to `ui/src/generated/*.d.ts`.
- **Network Perimeter:** Internal services live exclusively on `internal: true`; outbound HTTPS passes through Envoy 1.40 `CONNECT` allowlist; inbound traffic enters through Caddy 2.
