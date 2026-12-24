# Observability, Distributed Tracing & Alerting

This platform enforces automatic monitoring, distributed tracing, API dashboarding, and provisional alerting out of the box using **100% free open-source components**:

- **Prometheus** (`/prometheus/`) — scrapes every Rust microservice, Tempo, and Alertmanager every 10s.
- **Grafana OSS** (`/grafana/`) — pre-provisioned with Prometheus, Tempo, and Alertmanager datasources plus two live dashboards:
  1. **Platform Overview & Alerts** (`platform-overview`)
  2. **Automatic API Observability** (`api-observability`)
- **Grafana Tempo OSS** — receives OTLP HTTP/gRPC spans on `tempo:4318` / `tempo:4317`.
- **Alertmanager** (`/alerts/`) — routes provisional alert rules defined in [alerts.yml](../infra/observability/prometheus/alerts.yml).

## Automatic API Dashboarding Contract

Every HTTP microservice MUST wrap its final Axum router with `app_http::observe_router(app, service_name)` (enforced by `scripts/check-architecture.sh`). That single line automatically emits:
- `http_requests_total{service, method, route, status}`
- `http_request_duration_seconds{service, method, route}` (histogram for p50/p95/p99)
- `http_requests_in_flight{service}`
- Structured `tracing::info_span!("http.request", ...)` exported via OTLP to Tempo with `x-request-id` and `traceparent` propagation.

## Provisional Demo Alerts
Defined in `infra/observability/prometheus/alerts.yml`:
- `ServiceDown` (critical when `up == 0` for 30s)
- `HighHttpErrorRate` (warning when 5xx rate > 5%)
- `HighHttpLatencyP95` (warning when p95 > 500ms)
- `ScaffoldDemoAlertTriggered` (interactive demo alert toggled from the UI **Scaffold Demo** tab or `POST /demo/api/v1/demo/alert`)
- `ProvisionalDemoHeartbeat` (informational pipeline verification)
