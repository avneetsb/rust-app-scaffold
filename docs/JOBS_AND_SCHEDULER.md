# Long-Running & Scheduled Background Jobs (`crates/app-jobs`)

`crates/app-jobs` provides a durable, pure-Rust, **hexagonal (Ports & Adapters)** engine for long-running asynchronous tasks and recurring scheduled jobs (interval or cron).

## Architecture
- **Domain:** `JobSpec`, `JobRecord`, `JobRunRecord`, `JobStatus` (`pending`, `running`, `succeeded`, `failed`, `cancelled`), `JobSchedule` (`once`, `interval`, `cron`).
- **Ports:** `JobStore` (persistence) and `JobHandler` (business logic).
- **Adapters:** `SeaOrmJobStore` (PostgreSQL via `app_pools::DbPool` using `FOR UPDATE SKIP LOCKED` safe multi-worker claiming) and `InMemoryJobStore` (fast unit tests).
- **Engine:** `JobEngine` executes jobs via `app_pools::AsyncTaskPool` with exponential backoff retries (`2^attempt` seconds, capped at 300s), cooperative cancellation (`ctx.is_cancelled()`), progress reporting (`ctx.report_progress(pct, msg)`), OpenTelemetry spans (`job.execute`), and Prometheus metrics.

## Database Tables (`m0005_create_jobs_tables.rs`)
- `background_jobs` — job definitions, schedules, progress (`0..=100`), attempts, cancellation flag, `next_run_at`.
- `job_runs` — immutable per-attempt history, structured JSON output, errors, timestamps.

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
