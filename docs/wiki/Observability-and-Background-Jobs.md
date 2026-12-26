# Observability & Background Jobs

Core runtime stays lean by default; full observability launches opt-in via `--profile obs` (`make up-obs`).

## Observability Stack (`--profile obs`)

- **Automatic Router Instrumentation (`app_http::observe_router`):** Every HTTP microservice (including `factory-control`) exports `/metrics`, injects correlation IDs (`x-request-id`), enforces body limits & security headers, and ships OTLP traces to **Grafana Tempo** when `OTEL_EXPORTER_OTLP_ENDPOINT` is configured.
- **Alert Forwarding (+ Zero-SPOF Fallback):** **Alertmanager** forwards alerts to `POST /api/v1/alerts/webhook` on `api-gateway` (`Authorization: ApiKey`), which dispatches via shared `app_notify::build_notifier` (ntfy or HMAC webhook). Setting `ALERTMANAGER_FALLBACK_WEBHOOK_URL` injects a direct secondary webhook routed via Envoy so critical alerts still deliver when `api-gateway` is offline.
- **Operational Alerts (`alerts.yml`):** Includes `ServiceDown`, `HighHttpErrorRate`, `HighHttpLatencyP95`, `BackgroundJobFailures`, `EventWorkerDlqSpike`, `WritePoolDroppedEvents`, `AsyncPoolExhausted`, and `HighInFlightRequests`.
- **Demo Alert Isolation:** `ProvisionalDemoHeartbeat` lives cleanly inside `# DEMO_BEGIN..# DEMO_END` in `infra/observability/prometheus/alerts.yml` so `./scripts/remove-demo.sh --apply` strips it cleanly.
- **Grafana OSS (`/grafana/`):** Pre-provisioned dashboards (incl. Background Jobs, DLQ/Dropped Writes, and Async Pool Permits panels) and Tempo trace correlation (anonymous access disabled by default; ops routes gated via Caddy `forward_auth`).

## Durable Background & Scheduled Jobs (`crates/app-jobs`)

- Backed by PostgreSQL (`FOR UPDATE SKIP LOCKED`) with retries, progress percentage, cancellation checks, stale-lock recovery (`recover_stale_running`), and `JoinSet` graceful shutdown.
- **Automated Maintenance Schedules in `event-worker`:**
  - `sys.ensure_partitions`: creates upcoming `telemetry_events_YYYY_MM` partitions and **prunes partitions older than `TELEMETRY_RETENTION_DAYS`**.
  - `sys.purge_expired_trash`: daily cleanup purging expired 30-day soft-delete snapshots from `trash_bin`.
  - `sys.weekly_maintenance`: weekly (7-day) health digest sent via `app-notify` summarizing items, 7-day job successes/failures, active trash, audit events, and telemetry partitions (`Warning` severity when `jobs_failed_7d > 0`).
- `event-worker` exposes `/healthz` + `/metrics` with graceful shutdown wired cleanly to `sched_rx.clone()`.
