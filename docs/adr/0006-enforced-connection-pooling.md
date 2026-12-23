# ADR-0006: Enforced Centralized Connection Pooling (`app-pools`)

- **Status:** Accepted
- **Date:** 2026-12-23

## Decision
Centralize all 7 pool types inside `crates/app-pools` (DB, Redis, HTTP, NATS Queue, Async concurrency semaphore, Batched WritePool, and async non-blocking LogPoolGuard via `app-telemetry`). Forbid direct raw constructors elsewhere via `scripts/check-architecture.sh`.

## Consequences
Bounded memory/socket usage under burst load, unified timeouts, graceful shutdown drains, and zero accidental pool sprawl.
