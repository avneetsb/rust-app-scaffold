# Hexagonal Architecture (Ports & Adapters)

Every reusable capability in this monorepo separates **business logic** from **infrastructure** so components remain testable, replaceable, and easy for agents to extend without side effects:

```mermaid
flowchart LR
  subgraph Driving["Driving Adapters (Inbound)"]
    HTTP["Axum HTTP (services/*)"]
    QueueIn["NATS Consumer (event-worker)"]
    Sched["Job Scheduler (app-jobs)"]
    UI["React + shadcn/ui (ui/)"]
  end

  subgraph Core["Domain & Ports (crates/*)"]
    Domain["app-core (Errors, Types, SecretString)"]
    Ports["Traits: CacheStore, EventPublisher, SecretProvider, Embedder, JobStore, JobHandler"]
  end

  subgraph Driven["Driven Adapters (Outbound)"]
    PG["PostgreSQL + pgvector (SeaORM)"]
    Valkey["Valkey / Redis"]
    NATS["NATS JetStream"]
    Bao["OpenBao KVv2"]
    ML["Deterministic / Burn ML"]
    Mem["In-Memory Test Fakes"]
  end

  UI --> HTTP
  HTTP --> Ports
  QueueIn --> Ports
  Sched --> Ports
  Ports --> Domain
  Ports --> PG
  Ports --> Valkey
  Ports --> NATS
  Ports --> Bao
  Ports --> ML
  Ports --> Mem
```

## Rule of Thumb for New Features
1. Define domain types and **port trait** in `crates/*` first.
2. Add an **in-memory fake adapter** alongside the production adapter for fast unit tests.
3. Wire production pools strictly via `crates/app-pools`.
4. Connect thin **driving adapters** in `services/*` wrapped with `app_http::observe_router`.
