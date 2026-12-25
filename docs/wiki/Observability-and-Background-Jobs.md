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

- `app-jobs` runs in **`event-worker`** (survives `remove-demo.sh`), pre-seeds `sys.ensure_partitions` and `sys.refresh_olap_views`, uses `SELECT cancel_requested FOR UPDATE` inside atomic SeaORM transactions, bounds claims by `AsyncTaskPool` permits, and drains active `JoinSet` jobs for up to 25s on shutdown.
- `event-worker` ACKs NATS JetStream messages **only after** PostgreSQL commits each `WritePool` batch, emits `event_worker_dlq_total{subject}`, and notifies via `app-notify` on DLQ events.
