# ADR-0004: NATS JetStream for Event & Queue Management

- **Status:** Accepted
- **Date:** 2026-12-23

## Decision
Use **NATS Server 2.15 with JetStream** (Apache-2.0) and `async-nats` via `app-pools::QueuePool` and `app-events`.

## Consequences
Tiny memory footprint, durable streams, pull consumers, dead-letter subjects (`dlq.*`), and simple single-binary operation.
