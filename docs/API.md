# API Reference (OpenAPI 3.1)

All HTTP microservices emit live OpenAPI 3.1 JSON generated directly from Rust types via `utoipa`, automatically wrapped with `app_http::observe_router` (metrics, tracing, correlation IDs, 2 MiB body limit, security headers) and protected on `/api/*` by `app-auth`.

## Request & Auth Flow

```mermaid
sequenceDiagram
  autonumber
  participant C as Client / UI
  participant I as Caddy Ingress
  participant G as api-gateway
  participant A as app-auth + RateLimiter
  participant D as DB / Redis / NATS

  C->>I: POST /api/v1/auth/login
  I->>G: Forward with x-request-id
  G->>A: Check login RateLimiter (10/min)
  A-->>G: Verify Argon2id owner credentials
  G-->>C: 200 OK + HttpOnly Session Cookie
  C->>I: GET /api/v1/items/export?format=csv
  I->>G: Forward request
  G->>A: require_auth middleware
  A-->>G: AuthPrincipal injected
  G->>D: Paginated query (<=100/page, max 10,000 rows)
  D-->>G: RFC 4180 CSV + X-Exported-Rows + Content-Disposition
  G-->>C: 200 OK (nosniff, no-store, x-request-id)
```

## Live OpenAPI 3.1 Contracts & Codegen

| Service | Live URL | Committed Snapshot | Generated TS Types |
|---------|----------|--------------------|--------------------|
| `api-gateway` | `GET /openapi.json` | `contracts/openapi/api-gateway.json` | `ui/src/generated/api-gateway.d.ts` |
| `ml-service` | `GET /openapi/ml.json` | `contracts/openapi/ml-service.json` | `ui/src/generated/ml-service.d.ts` |
| `factory-control` | `GET /studio-api/openapi.json` | `contracts/openapi/factory-control.json` | `ui/src/generated/factory-control.d.ts` |
| `scaffold-demo` | `GET /openapi/demo.json` | `contracts/openapi/scaffold-demo.json` | `ui/src/generated/scaffold-demo.d.ts` |

Regenerate snapshots and TypeScript definitions anytime routes change:

```bash
make contracts
# Runs: cargo factory openapi-export && cargo factory codegen-ts
```

CI and `cargo factory verify` check zero contract drift automatically.

## Core Endpoints

- **Auth (`api-gateway`):** `POST /api/v1/auth/login` (Argon2id/SHA-256 `ct_eq`, rate-limited HTTP `429` + `Retry-After`, `; Secure` in prod), `POST /api/v1/auth/logout`, `GET /api/v1/auth/me`
- **Metadata (`api-gateway`):** `GET /api/v1/meta` (returns `project_name`, `service_name`, and all `services`)
- **Items & Export (`api-gateway`):** `GET/POST /api/v1/items`, `GET/PUT/DELETE /api/v1/items/{id}` (audited + soft-delete trash snapshot), `GET /api/v1/items/export?format=csv|json|ndjson` (paginated `1..=100`, max 10,000 rows, sets `X-Exported-Rows` & `Content-Disposition`)
- **Audit Log & Trash Bin (`api-gateway`):** `GET /api/v1/audit?limit=N`, `GET /api/v1/trash?limit=N`, `POST /api/v1/trash/{id}/restore`
- **Signed Webhooks & Alerts (`api-gateway`):** `POST /api/v1/webhooks/verify` (constant-time replay-safe HMAC-SHA256 using dedicated `WEBHOOK_SIGNING_SECRET`), `POST /api/v1/alerts/webhook` (Alertmanager -> `app-notify`, accepts `Authorization: ApiKey`)
- **Jobs (`api-gateway` + `event-worker`):** `GET/POST /api/v1/jobs`, `POST /api/v1/jobs/{id}/cancel`, `GET /api/v1/jobs/{id}/runs`
- **Blobs (`api-gateway`):** `GET/POST /api/v1/blobs` (base64, max 1 MiB JSON), `GET/DELETE /api/v1/blobs/{key}`
- **ML (`ml-service`):** `GET /api/v1/models`, `POST /api/v1/embed`, `POST /api/v1/similarity`
- **Factory Studio (`factory-control`, `--profile studio`, non-production only):**
  - `GET /api/v1/studio/status`
  - `GET /api/v1/studio/blueprints`
  - `POST /api/v1/studio/specs/draft` (Plain-English AI Spec Drafter via `app-llm` with deterministic validated YAML fallback)
  - `POST /api/v1/studio/specs/preview` (dry-run validation & planned files)
  - `POST /api/v1/studio/specs/apply` (gated by `FACTORY_ALLOW_WRITE=true`)
  - `GET /api/v1/studio/timemachine` (snapshots, backups, worktree transactions)
  - `GET /api/v1/studio/health/incidents` (plain-English dependency/job report)
  - `POST /api/v1/studio/self-heal` (`recover_stale_jobs`, `cancel_job`, `test_notification`, `test_llm`)
  - `GET /api/v1/studio/integrations` (redacted config status)
- **Scaffold Demo (`scaffold-demo`):** `POST /api/v1/demo/run-e2e`, `GET/POST /api/v1/demo/alert`, `GET/POST /api/v1/demo/jobs`, `POST /demo/api/v1/demo/jobs/{id}/cancel`, `GET /api/v1/demo/jobs/{id}/runs`
- **Probes:** Public `GET /healthz`, `GET /readyz`, `GET /openapi*.json`; authenticated (`forward_auth`) `GET /metrics`, `/prometheus/*`, `/alerts/*`

## Standard Error Envelope

All non-2xx responses return `ErrorBody`:

```json
{
  "code": "VALIDATION_ERROR",
  "message": "name cannot be empty",
  "correlation_id": "0194..."
}
```

Internal errors are redacted so sensitive details (SQL, tokens, stack traces) never leak to clients.
