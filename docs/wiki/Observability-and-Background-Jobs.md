# Observability & Background Jobs

Observability is **opt-in via `--profile obs`** (`make up-obs`) to keep the core runtime lean, while every microservice always exposes `/metrics`, `/healthz`, and structured JSON logs.

## Background Job State Machine (`crates/app-jobs`)

```mermaid
stateDiagram-v2
  [*] --> pending: enqueue(JobSpec)
  pending --> running: claim_due (FOR UPDATE SKIP LOCKED)
  running --> succeeded: handler Ok(output)
  running --> pending: transient error (backoff)
  running --> failed: max_attempts exhausted
  running --> pending: recover_stale_running
  pending --> cancelled: cancel(id)
  running --> cancelled: cooperative cancel
  succeeded --> pending: interval / cron schedule
```

## Observability Stack (`make up-obs`)

- **Prometheus** (`/prometheus/`) scrapes `api-gateway`, `ml-service`, `event-worker`, `scaffold-demo`, `tempo`, and `alertmanager`.
- **Grafana OSS** (`/grafana/`) auto-provisions datasources and two dashboards (**Platform Overview & Alerts** and **Automatic API Observability**). Login uses `GRAFANA_ADMIN_USER` / `GRAFANA_ADMIN_PASSWORD` from `.env`.
- **Grafana Tempo** receives OTLP traces when `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
- **Alertmanager** (`/alerts/`) evaluates provisional rules (`ServiceDown`, `HighHttpErrorRate`, `HighHttpLatencyP95`, `ScaffoldDemoAlertTriggered`).

## Durability Guarantees

- `app-jobs` wraps run/job updates in atomic SeaORM transactions (`mark_completed` / `mark_failed`), runs startup + periodic stale-lock recovery, and shuts down cleanly on `watch` signal.
- `app-cache` emits `cache_ops_total{op, result}` counters; `event-worker` emits `event_worker_dlq_total{subject}` when routing malformed payloads to `dlq.*`.
