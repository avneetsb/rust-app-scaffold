# Usage Examples

```bash
# Create an item (writes to PostgreSQL, warms Valkey cache, emits NATS JetStream event)
curl -X POST http://127.0.0.1:8080/api/v1/items \
  -H 'Content-Type: application/json' \
  -d '{"name":"sensor-a","description":"edge telemetry unit"}'

# List items with bounded pagination
curl "http://127.0.0.1:8080/api/v1/items?page=1&per_page=20"

# Compute an embedding via ml-service
curl -X POST http://127.0.0.1:8080/ml/api/v1/embed \
  -H 'Content-Type: application/json' \
  -d '{"text":"rust containerized vector database"}'

# Export database snapshots (CSV + compressed pg_dump)
make export-db
```
