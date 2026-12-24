# Scaffold Demo — Throwaway End-to-End Microservice

`services/scaffold-demo` (**Scaffold Demo**) is an intentionally throwaway microservice that validates and showcases every subsystem end-to-end:

1. **OpenBao Secret Manager** (`app-secrets` via `HttpClientPool`)
2. **PostgreSQL OLTP + Bounded `AsyncTaskPool`** (`app-db` create → read → delete)
3. **Partitioned Time-Series Ingestion** (`telemetry_events`)
4. **Valkey / Redis Pooled Cache** (`set → hit → del`)
5. **NATS JetStream Event Bus** (`events.items.created`)
6. **Pure-Rust ML Flow** (`app-ml` embedding + cosine similarity)
7. **Automatic Observability & Tracing** (`observe_router`, Prometheus metrics, OTLP traces to Tempo)
8. **Provisional Alert Trigger** (`POST /demo/api/v1/demo/alert` toggles `scaffold_demo_alert_active`)

## Interactive UI
Open `http://127.0.0.1:8080/` → **Scaffold Demo** tab for vibrant light/dark palette switching, one-click E2E execution with step-by-step latency evidence, demo alert toggling, and direct links to Grafana/Prometheus/Alertmanager.

## Clean Removal
```bash
./scripts/remove-demo.sh
```
Follow the printed 5-step checklist to remove references from `Cargo.toml`, `compose.yaml`, `Caddyfile`, `prometheus.yml`, and `ui/src/App.tsx`.
