# SPEC-0001: Platform Core Contracts & SLAs

- **Version:** 0.1.0
- **API Standard:** OpenAPI 3.1 (`/openapi.json`, `/openapi/ml.json`)
- **Database Schema:** Managed exclusively via `app-migrations` (`items`, `telemetry_events`, `item_embeddings`, `telemetry_hourly_summary`)
- **Error Contract:** `ErrorBody { code, message, correlation_id }` with internal detail redaction
- **Health Probes:** `/healthz` (liveness) and `/readyz` (DB + Redis + NATS + OpenBao readiness)
- **Metrics:** Prometheus text format on `/metrics`
- **Graceful Shutdown:** Drains HTTP listeners, flushes `WritePool`, and flushes `LogPoolGuard`
