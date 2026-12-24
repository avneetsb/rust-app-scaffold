# Hexagonal Architecture (Ports & Adapters)

Every reusable capability in this monorepo separates **business logic** from **infrastructure** so components remain testable, replaceable, and easy for agents (including small local models) to extend without unintended side effects.

## Ports & Adapters Overview

```mermaid
flowchart LR
  subgraph Driving["Driving Adapters (Inbound)"]
    HTTP["Axum HTTP (services/*)"]
    QueueIn["NATS Consumer (event-worker)"]
    Sched["Job Scheduler (app-jobs)"]
    UI["React 19 + shadcn/ui (ui/)"]
    CLI["cargo factory (crates/xtask)"]
  end

  subgraph Core["Domain & Ports (crates/*)"]
    Domain["app-core (AppError, Types, SecretString)"]
    Ports["Traits: AuthProvider, CacheStore, EventPublisher, SecretProvider, BlobStore, Notifier, JobStore, JobHandler, Embedder"]
  end

  subgraph Driven["Driven Adapters (Outbound)"]
    PG["PostgreSQL 17 + pgvector (SeaORM)"]
    Valkey["Valkey 8 / Redis"]
    NATS["NATS JetStream + DLQ"]
    Bao["OpenBao KVv2"]
    FS["LocalFsBlobStore (blobs_data)"]
    Hook["Ntfy / HMAC Webhook"]
    ML["Baseline / Burn ML"]
    Mem["In-Memory Test Fakes"]
  end

  UI --> HTTP
  CLI --> Ports
  HTTP --> Ports
  QueueIn --> Ports
  Sched --> Ports
  Ports --> Domain
  Ports --> PG
  Ports --> Valkey
  Ports --> NATS
  Ports --> Bao
  Ports --> FS
  Ports --> Hook
  Ports --> ML
  Ports --> Mem
```

## Port Inventory

| Crate | Port Trait | Production Adapter | Test Fake |
|-------|------------|--------------------|-----------|
| `app-auth` | `AuthProvider` | `SingleOwnerAuth` | Unit test config |
| `app-cache` | `CacheStore` | `PooledRedisCache` | `InMemoryCache` |
| `app-events` | `EventPublisher` | `JetStreamPublisher` | `RecordingPublisher` |
| `app-secrets` | `SecretProvider` | `OpenBaoClient` | Custom stub |
| `app-storage` | `BlobStore` | `LocalFsBlobStore` | `InMemoryBlobStore` |
| `app-notify` | `Notifier` | `NtfyNotifier`, `WebhookNotifier` | `NoopNotifier` |
| `app-jobs` | `JobStore`, `JobHandler` | `SeaOrmJobStore` | `InMemoryJobStore` |
| `app-ml` | `MlFlow` / `ModelRegistry` | `BaselineEmbedder` | Deterministic stub |

## Rule of Thumb for New Features

1. Define domain types and **port trait** in `crates/*` first.
2. Add an **in-memory fake adapter** alongside the production adapter for fast offline unit tests.
3. Wire production pools strictly via `crates/app-pools` (enforced by `scripts/check-architecture.sh` and `crates/arch-tests`).
4. Connect thin **driving adapters** in `services/*` wrapped with `app_http::observe_router` and `app_http::shutdown_signal`.
