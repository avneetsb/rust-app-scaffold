# Architecture Overview

## Layering DAG
1. `crates/app-core` — Zero-I/O errors, types, validation, `SecretString`, `HealthCheck` trait.
2. `crates/app-config` & `crates/app-telemetry` — Validated config + non-blocking async logs & metrics.
3. `crates/app-pools` — Sole constructor of DB, Redis, HTTP, NATS, async semaphore, and batched write pools.
4. `crates/app-secrets`, `app-cache`, `app-events`, `app-db`, `app-migrations`, `app-http`, `app-ml`, `app-testkit`.
5. `services/api-gateway`, `event-worker`, `ml-service`, `migrator` — Thin composition roots only.

## Request & Event Flow
`Client -> Caddy (ingress) -> api-gateway -> (PostgreSQL + Valkey + NATS JetStream) -> event-worker -> batched WritePool -> PostgreSQL`.
