# SPEC-0001: Platform Core Contracts & SLAs

Canonical runtime and contract specifications enforced by automated tests and CI gates.

## Runtime & API Contracts

- **Version:** 0.1.0 (Edition 2024, MSRV 1.95+)
- **API Standard:** OpenAPI 3.1 (`/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json`) with committed snapshots under `contracts/openapi/` and generated TS types under `ui/src/generated/`.
- **Authentication:** `app-auth` (`SingleOwnerAuth`) required on all `/api/*` routes in all environments; login rate-limited (10 req/min/user).
- **Database Schema:** Managed exclusively via `app-migrations` (`items`, `item_embeddings`, `telemetry_events`, `telemetry_hourly_summary`, `background_jobs`, `job_runs`).
- **Config Sync:** Every `AppConfig` field must appear in `.env.example` (verified by `arch-tests`); local `.env` synced non-destructively via `cargo factory env-sync`.
- **Error Contract:** `ErrorBody { code, message, correlation_id }` with internal detail redaction and `2 MiB` body limit.
- **Health Probes:** Public `/healthz` (liveness) and `/readyz` (DB + Redis + NATS + OpenBao readiness); explicit Docker `HEALTHCHECK` on every container.
- **Metrics & Tracing:** Prometheus text format on `/metrics`; OTLP spans exported when `OTEL_EXPORTER_OTLP_ENDPOINT` is set (`--profile obs`).
- **Durability & Shutdown:** `SIGINT` + `SIGTERM` via `app_http::shutdown_signal`, JetStream DLQ routing (`dlq.*`), stale job recovery, transactional telemetry batches, and `pg_dump` + `blobs_data` backups.
