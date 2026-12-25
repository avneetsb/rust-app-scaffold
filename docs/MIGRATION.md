# Database Schema & Migration Guide

All schema changes are governed strictly by **SeaORM migrations** in `crates/app-migrations`. Raw ad-hoc `ALTER TABLE` statements outside migrations are prohibited.

## Migration & Entity Schema Flow

```mermaid
flowchart LR
  Scaffold["cargo factory scaffold-entity <name>"] --> Mig["crates/app-migrations/src/m000N_*.rs"]
  Mig --> Reg["Migrator::migrations()"]
  Reg --> Entity["crates/app-db Entity & Repository"]
  Entity --> Container["migrator One-Shot Container"]
  Container --> DB["PostgreSQL 17 + pgvector"]
  DB -- "service_completed_successfully" --> Svcs["api-gateway, event-worker, scaffold-demo"]
  DB --> Backup["scripts/backup.sh (pg_dump + blobs_data)"]
```

## Step-by-Step Procedure

1. Scaffold or add a file `crates/app-migrations/src/m000N_description.rs` implementing `MigrationTrait`.
2. Register it in `Migrator::migrations()` in `crates/app-migrations/src/lib.rs`.
3. Update matching entity definitions and transactional repository helpers in `crates/app-db`.
4. Ensure both `up()` and `down()` are reversible and idempotent.
5. Run the `migrator` container (`docker compose up migrator`) — dependent services wait on `service_completed_successfully`.
6. Take a personal snapshot before destructive migrations using `make backup` (restorable via `make restore ARCHIVE=...`).

## Current Migrations

| Version | Table / Purpose |
|---------|-----------------|
| `m0001` | `items` (OLTP UUIDv7 primary entity) |
| `m0002` | `item_embeddings` (`pgvector` vector similarity) |
| `m0003` | `telemetry_events` (partitioned time-series + BRIN) |
| `m0004` | `telemetry_hourly_summary` (OLAP materialized view) |
| `m0005` | `background_jobs` + `job_runs` (`app-jobs` scheduler) |
| `m0006` | `audit_logs` + `trash_bin` (`app-audit` immutable log & soft-delete restore) |
<!-- FACTORY_ANCHOR:migrations_table -->

Export tables cleanly via `infra/db/export.sh` (uses `\COPY (SELECT * FROM ...) TO ...` for partitioned tables).
