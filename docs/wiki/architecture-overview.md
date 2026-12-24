# Architecture Overview

This workspace enforces a strict acyclic **libraries-first monorepo** where reusable crates under `crates/*` encapsulate domain logic, ports, and pooled adapters, while microservices under `services/*` are thin composition roots.

## Crate Layering DAG

```mermaid
flowchart TD
  Core["L0: app-core (Errors, Types, SecretString, HealthCheck)"]
  Cfg["L1: app-config (Figment + Env Validation)"]
  Tel["L1: app-telemetry (Tracing, Metrics, OTLP)"]
  Pools["L2: app-pools (DB, Redis, HTTP, NATS, Async, WritePool)"]
  Secrets["L3: app-secrets (OpenBao KVv2)"]
  Cache["L3: app-cache (Valkey RESP3 + InMemory)"]
  Events["L3: app-events (JetStream + DLQ + Recording)"]
  Db["L3: app-db & app-migrations (SeaORM + pgvector)"]
  Auth["L3: app-auth (SingleOwnerAuth + Session Cookie)"]
  Http["L3: app-http (observe_router, shutdown_signal, ApiError)"]
  Jobs["L4: app-jobs (Scheduler + Recovery)"]
  Storage["L3: app-storage (LocalFsBlobStore + InMemory)"]
  Notify["L3: app-notify (ntfy + HMAC Webhook)"]
  Resil["L3: app-resilience (RateLimiter, Breaker, Idempotency)"]
  Ml["L3: app-ml (ModelRegistry + Cosine + Burn)"]
  Svc["L5: services/* (api-gateway, ml-service, event-worker, migrator, scaffold-demo)"]

  Cfg --> Core
  Tel --> Cfg
  Pools --> Cfg
  Secrets --> Pools
  Cache --> Pools
  Events --> Pools
  Db --> Pools
  Auth --> Core
  Http --> Core
  Jobs --> Db
  Storage --> Core
  Notify --> Pools
  Resil --> Cache
  Ml --> Core
  Svc --> Secrets
  Svc --> Cache
  Svc --> Events
  Svc --> Db
  Svc --> Auth
  Svc --> Http
  Svc --> Jobs
  Svc --> Storage
  Svc --> Notify
  Svc --> Resil
  Svc --> Ml
```

## Network Topology & Isolation

```mermaid
flowchart LR
  subgraph Host["Host Machine"]
    Client["Browser / CLI"]
  end
  subgraph Edge["edge bridge"]
    Ingress["Caddy 2 Ingress (:8080 / :8443)"]
  end
  subgraph Internal["internal: true bridge"]
    UI["ui (:8080)"]
    API["api-gateway (:3000)"]
    ML["ml-service (:3001)"]
    Demo["scaffold-demo (:3002)"]
    Worker["event-worker (:9092)"]
    DB["db (PG17 + pgvector)"]
    Redis["redis (Valkey 8)"]
    NATS["nats (JetStream)"]
    Bao["openbao (KVv2)"]
    Egress["envoy egress (:3128)"]
  end
  subgraph Out["egress_net bridge"]
    Ext["Allowlisted Upstream APIs"]
  end

  Client --> Ingress
  Ingress --> UI
  Ingress --> API
  Ingress --> ML
  Ingress --> Demo
  API --> DB
  API --> Redis
  API --> NATS
  API --> Bao
  API --> Egress
  ML --> Egress
  Worker --> NATS
  Worker --> DB
  Egress --> Ext
```

## Layer Summary

1. **L0 `app-core`** — Zero-I/O errors (`AppError`), pagination, validation, `SecretString`, `HealthCheck`.
2. **L1 `app-config` & `app-telemetry`** — Validated config (`AppConfig`) + non-blocking async logs, Prometheus metrics, and opt-in OTLP traces.
3. **L2 `app-pools`** — Sole constructor of DB (with startup retry), Redis, HTTP (`no_proxy`), NATS (with startup retry), async semaphore, and batched `WritePool`.
4. **L3–L4 Domain & Adapters** — `app-secrets`, `app-cache`, `app-events`, `app-db`, `app-migrations`, `app-auth`, `app-http`, `app-jobs`, `app-storage`, `app-notify`, `app-resilience`, `app-ml`, `app-testkit`.
5. **L5 `services/*` & Tooling** — `api-gateway`, `event-worker`, `ml-service`, `migrator`, `scaffold-demo`, plus `crates/xtask` (`cargo factory`) and `crates/arch-tests`.
