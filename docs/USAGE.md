# Usage Examples

## Authenticated API, Export, Audit, Studio & PR Workflows

All `/api/*` endpoints enforce `app-auth`. Sign in first using the cookie jar (`/tmp/cj`) or pass `X-API-Key: $OWNER_API_KEY` / `Authorization: ApiKey $OWNER_API_KEY`:

```bash
# 1. Authenticate (uses OWNER_USERNAME / OWNER_PASSWORD from .env)
curl -c /tmp/cj -X POST http://127.0.0.1:8080/api/v1/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"username":"owner","password":"<your-owner-password>"}'

# 2. Check dynamic platform metadata
curl -b /tmp/cj http://127.0.0.1:8080/api/v1/meta

# 3. Create, list, and export items (CSV, JSON, or NDJSON)
curl -b /tmp/cj -X POST http://127.0.0.1:8080/api/v1/items \
  -H 'Content-Type: application/json' \
  -d '{"name":"sensor-a","description":"edge telemetry unit"}'
curl -b /tmp/cj "http://127.0.0.1:8080/api/v1/items?page=1&per_page=20"
curl -b /tmp/cj -o items.csv "http://127.0.0.1:8080/api/v1/items/export?format=csv"

# 4. Inspect immutable audit log and 30-day trash bin
curl -b /tmp/cj "http://127.0.0.1:8080/api/v1/audit?limit=10"
curl -b /tmp/cj "http://127.0.0.1:8080/api/v1/trash?limit=10"
# Restore a deleted record:
curl -b /tmp/cj -X POST "http://127.0.0.1:8080/api/v1/trash/<trash-id>/restore"

# 5. Compute an embedding via ml-service
curl -b /tmp/cj -X POST http://127.0.0.1:8080/ml/api/v1/embed \
  -H 'Content-Type: application/json' \
  -d '{"text":"rust containerized vector database"}'

# 6. Draft a FeatureSpec YAML from plain English (with --profile studio running)
curl -b /tmp/cj -X POST http://127.0.0.1:8080/studio-api/api/v1/studio/specs/draft \
  -H 'Content-Type: application/json' \
  -d '{"prompt":"Track recurring subscriptions with amount cents, renewal date, and nightly reminder"}'

# 7. Run the 7-step Scaffold Demo E2E verification
curl -b /tmp/cj -X POST http://127.0.0.1:8080/demo/api/v1/demo/run-e2e

# 8. Backup, verify restore drill, and deploy signed GHCR release
make backup
make restore-drill
./scripts/deploy-solo.sh --prod --pull --version v1.0.0

# 9. Ship a change through an isolated worktree PR against protected main
cargo factory tx begin add-widget --from-origin
cargo factory tx pr add-widget --title "feat(api): add widget endpoint" --auto-merge
cargo factory tx gc
```
