# Scaffold Demo — Throwaway End-to-End Microservice

`services/scaffold-demo` (**Scaffold Demo**) is an intentionally throwaway microservice that validates and showcases every subsystem end-to-end (7 live verification checks):

1. **OpenBao Secret Manager** (`app-secrets` via `HttpClientPool` with `no_proxy` bypass)
2. **PostgreSQL OLTP + Bounded `AsyncTaskPool`** (`app-db` create -> read -> delete)
3. **Partitioned Time-Series Ingestion** (`telemetry_events` via transactional `insert_telemetry_batch`)
4. **Valkey / Redis Pooled Cache** (`set -> hit -> del`)
5. **NATS JetStream Event Bus** (`events.items.created`)
6. **Pure-Rust ML Flow** (`app-ml` embedding + cosine similarity)
7. **Local-Volume Blob Storage** (`app-storage` `LocalFsBlobStore` `put -> get -> delete` on `blobs_data`)

It also showcases:
- **Durable Background & Cron Jobs** (`app-jobs` with stale-lock recovery and graceful scheduler shutdown)
- **Automatic Observability & Tracing** (`observe_router`, Prometheus metrics, opt-in OTLP traces to Tempo)
- **Provisional Alert Trigger** (`POST /demo/api/v1/demo/alert` toggles `scaffold_demo_alert_active`)

## Interactive UI

Open `http://127.0.0.1:8080/`, sign in as the configured owner, and open the **Scaffold Demo** tab for vibrant light/dark palette switching, one-click 7-step E2E execution with per-step latency evidence, job queue controls, demo alert toggling, and direct links to Grafana/Prometheus/Alertmanager (`--profile obs`).

All UI calls route through typed `api.*` helpers in `ui/src/lib/api.ts` (never raw `fetch()`).

## Clean Removal

```bash
./scripts/remove-demo.sh          # dry-run preview (default)
./scripts/remove-demo.sh --apply  # cleanly removes service, routes, UI tab, and OpenAPI/TS artifacts
```

You can also run `make remove-demo` or `make remove-demo APPLY=1`.
