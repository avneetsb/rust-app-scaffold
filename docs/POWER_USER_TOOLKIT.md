# Solo Power-User Toolkit

Phase 6 completes the Solo Autonomous Software Factory roadmap with six lightweight, zero-extra-container power-user capabilities for safely operating, exporting, auditing, and scaling personal applications on a single machine.

## Architecture Overview

```mermaid
flowchart TD
    Dev["Owner / Coding Agent"] --> MigLint["cargo factory check-migrations (up() SQL guard)"]
    Dev --> MultiApp["scripts/new-app-instance.sh (isolated clone + unique ports)"]
    UI["PWA Shell (manifest.webmanifest + sw.js)"] -->|"Network-first static; bypasses /api/*"| Gateway["api-gateway"]
    Gateway --> Audit["app-audit (SeaOrmAuditStore -> audit_logs + trash_bin)"]
    Gateway --> DataIO["app-io (CSV / JSON / NDJSON + schema hints)"]
    Gateway --> Hooks["app-webhooks (HMAC-SHA256 + retry + CircuitBreaker)"]
    Audit --> DB["PostgreSQL 17 (m0006_create_audit_logs)"]
```

## Capabilities

1. **Migration Safety Analyzer (`cargo factory check-migrations`):**
   - Scans `crates/app-migrations/src/m*.rs` (`up()` only; reversible `DROP TABLE` inside `down()` is permitted).
   - Flags `DROP TABLE`, `DROP COLUMN`, `TRUNCATE`, unbounded `DELETE FROM`, and `ALTER COLUMN ... SET NOT NULL` without `DEFAULT` as errors (override deliberately with `MIGRATION_ALLOW_DESTRUCTIVE`).
2. **Portable Data Bridge (`crates/app-io`):**
   - RFC 4180 CSV, pretty JSON, and streaming NDJSON import/export helpers plus `infer_tabular_schema` for Parquet/DuckDB export workflows.
   - Wired into `GET /api/v1/items/export?format=csv|json|ndjson`.
3. **Immutable Audit Log & Soft-Delete Trash Bin (`crates/app-audit` + `m0006`):**
   - Records `item.created`, `item.updated`, `item.deleted`, and `item.restored` events inside `audit_logs` and preserves deleted snapshots in `trash_bin` for 30 days.
   - Wired into `GET /api/v1/audit`, `GET /api/v1/trash`, and `POST /api/v1/trash/{id}/restore`.
4. **Inbound/Outbound Webhook Connector (`crates/app-webhooks`):**
   - Constant-time HMAC-SHA256 signature verification (`v1=<base64>`) with timestamp replay protection, plus retrying `PooledWebhookDispatcher` built strictly over `HttpClientPool` and `CircuitBreaker`.
   - Wired into `POST /api/v1/webhooks/verify`.
5. **PWA Offline Shell (`ui/`):**
   - Adds `ui/public/manifest.webmanifest`, `ui/public/icon.svg`, and `ui/public/sw.js` (caching static shell assets only while bypassing `/api/*`, `/ml/*`, `/demo/*`, `/studio-api/*`, `/metrics`, `/readyz`, and `/healthz`), plus an offline connectivity banner in `App.tsx`.
6. **Multi-App Solo Host Pack (`scripts/new-app-instance.sh`):**
   - Clones the scaffold into an isolated directory with unique `PROJECT_NAME` and non-conflicting HTTP/HTTPS/Studio ports (optionally stripping `scaffold-demo` via `--strip-demo`).

```bash
./scripts/new-app-instance.sh --name ledger-app --dest ../ledger-app --http-port 8090 --https-port 8453 --studio-port 3199 --strip-demo
```

See also [Migration Guide](MIGRATION.md), [Production Operations](PRODUCTION_OPS.md), and [Factory Studio](FACTORY_STUDIO.md).
