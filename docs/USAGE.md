# Usage Examples

## Authenticated API, Demo & Operations Workflow

All `/api/*` endpoints enforce `app-auth`. Sign in first using the cookie jar (`/tmp/cj`) or pass `Authorization: Bearer $OWNER_API_KEY`:

```bash
# 1. Authenticate (uses OWNER_USERNAME / OWNER_PASSWORD from .env)
curl -c /tmp/cj -X POST http://127.0.0.1:8080/api/v1/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"username":"owner","password":"change-me-owner-password"}'

# 2. Check dynamic platform metadata (includes scaffold_demo)
curl -b /tmp/cj http://127.0.0.1:8080/api/v1/meta

# 3. Create an item (writes to PostgreSQL, warms Valkey cache, emits NATS JetStream event)
curl -b /tmp/cj -X POST http://127.0.0.1:8080/api/v1/items \
  -H 'Content-Type: application/json' \
  -d '{"name":"sensor-a","description":"edge telemetry unit"}'

# 4. List items with bounded pagination
curl -b /tmp/cj "http://127.0.0.1:8080/api/v1/items?page=1&per_page=20"

# 5. Compute an embedding via ml-service
curl -b /tmp/cj -X POST http://127.0.0.1:8080/ml/api/v1/embed \
  -H 'Content-Type: application/json' \
  -d '{"text":"rust containerized vector database"}'

# 6. Run the 7-step Scaffold Demo E2E verification (incl. local-blob-storage)
curl -b /tmp/cj -X POST http://127.0.0.1:8080/demo/api/v1/demo/run-e2e

# 7. Backup & restore PostgreSQL + blobs_data volume
make backup
make restore ARCHIVE=./backups/backup_<timestamp>.tar.gz

# 8. Export database CSV/pg_dump snapshots
make export-db
```
