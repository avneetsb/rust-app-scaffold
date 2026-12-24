# Long-Running & Scheduled Background Jobs (`crates/app-jobs`)

`crates/app-jobs` provides a durable, pure-Rust, **hexagonal (Ports & Adapters)** engine for long-running asynchronous tasks and recurring scheduled jobs (interval or cron) with automatic stale-lock recovery and clean `SIGTERM` shutdown.

## Job Lifecycle State Machine

```mermaid
stateDiagram-v2
  [*] --> pending: enqueue(JobSpec)
  pending --> running: claim_due (FOR UPDATE SKIP LOCKED)
  running --> succeeded: handler Ok(output)
  running --> pending: transient error (attempts < max_attempts, backoff)
  running --> failed: attempts >= max_attempts
  running --> pending: recover_stale_running (crash timeout)
  pending --> cancelled: cancel(id)
  running --> cancelled: cancel_requested + cooperative stop
  succeeded --> pending: interval / cron next_run_at
  succeeded --> [*]
  failed --> [*]
  cancelled --> [*]
```

## Architecture & Durability Guarantees

- **Domain:** `JobSpec`, `JobRecord`, `JobRunRecord`, `JobStatus`, `JobSchedule` (`once`, `interval`, `cron`).
- **Ports:** `JobStore` (persistence incl. `recover_stale_running`) and `JobHandler` (business logic).
- **Adapters:** `SeaOrmJobStore` (PostgreSQL via `app_pools::DbPool` using `FOR UPDATE SKIP LOCKED` safe multi-worker claiming) and `InMemoryJobStore` (fast unit tests).
- **Engine:** `JobEngine::spawn_scheduler(poll_interval, max_batch, stale_timeout, shutdown_rx)` executes jobs via `app_pools::AsyncTaskPool`, performs **startup + periodic stale `running` recovery** (every 30 ticks), applies exponential backoff (`2^attempt` seconds, capped at 300s), supports cooperative cancellation (`ctx.is_cancelled()`), reports progress (`ctx.report_progress(pct, msg)`), emits OpenTelemetry spans (`job.execute`), and stops cleanly on `watch` shutdown signal.

## Database Tables (`m0005_create_jobs_tables.rs`)

- `background_jobs` — job definitions, schedules, progress (`0..=100`), attempts, cancellation flag, `next_run_at`.
- `job_runs` — immutable per-attempt history, structured JSON output, errors, timestamps.

## Scaffolding a New Job

```bash
cargo factory scaffold-job nightly-export
```

## Prometheus Metrics

- `jobs_enqueued_total{kind}`
- `jobs_completed_total{kind}`
- `jobs_failed_total{kind}`
- `jobs_active`
- `job_duration_seconds{kind}`

## Demo Endpoints (`scaffold-demo` via Caddy `/demo/*`)

- `GET  /demo/api/v1/demo/jobs`
- `POST /demo/api/v1/demo/jobs` (`schedule_type`: `once` | `interval` | `cron`)
- `POST /demo/api/v1/demo/jobs/{id}/cancel`
- `GET  /demo/api/v1/demo/jobs/{id}/runs`
