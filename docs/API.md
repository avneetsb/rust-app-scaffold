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
  C->>I: GET /api/v1/items (with Cookie or API Key)
  I->>G: Forward request
  G->>A: require_auth middleware
  A-->>G: AuthPrincipal injected
  G->>D: Bounded AsyncTaskPool query
  D-->>G: PageResponse<ItemDto>
  G-->>C: 200 OK (nosniff, no-store, x-request-id)
```

## Live OpenAPI 3.1 Contracts & Codegen

| Service | Live URL | Committed Snapshot | Generated TS Types |
|---------|----------|--------------------|--------------------|
| `api-gateway` | `GET /openapi.json` | `contracts/openapi/api-gateway.json` | `ui/src/generated/api-gateway.d.ts` |
| `ml-service` | `GET /openapi/ml.json` | `contracts/openapi/ml-service.json` | `ui/src/generated/ml-service.d.ts` |
| `scaffold-demo` | `GET /openapi/demo.json` | `contracts/openapi/scaffold-demo.json` | `ui/src/generated/scaffold-demo.d.ts` |

Regenerate snapshots and TypeScript definitions anytime routes change:

```bash
make contracts
# Runs: cargo factory openapi-export && cargo factory codegen-ts
```

CI verifies zero contract drift via `git diff --exit-code contracts/openapi/`.

## Core Endpoints

- **Auth (`api-gateway`):** `POST /api/v1/auth/login` (Argon2id/SHA-256 `ct_eq`, rate-limited by `(ip, username)` with HTTP `429` + `Retry-After`, `; Secure` in prod), `POST /api/v1/auth/logout`, `GET /api/v1/auth/me`
- **Metadata (`api-gateway`):** `GET /api/v1/meta` (returns `project_name`, `service_name`, and all `services`)
- **Items (`api-gateway`):** `GET/POST /api/v1/items`, `GET/PUT/DELETE /api/v1/items/{id}` (cached with `get_or_load_json` + jittered TTL)
- **Jobs (`api-gateway` + `event-worker`):** `GET/POST /api/v1/jobs`, `POST /api/v1/jobs/{id}/cancel`, `GET /api/v1/jobs/{id}/runs`
- **Blobs (`api-gateway`):** `GET/POST /api/v1/blobs` (base64, max 1 MiB JSON), `GET/DELETE /api/v1/blobs/{key}`
- **ML (`ml-service`):** `GET /api/v1/models`, `POST /api/v1/embed` (defaults to `config.ml_model_default`), `POST /api/v1/similarity`
- **Scaffold Demo (`scaffold-demo`):** `POST /api/v1/demo/run-e2e` (7 checks incl. `local-blob-storage`), `GET/POST /api/v1/demo/alert`, `GET/POST /api/v1/demo/jobs`, `POST /demo/api/v1/demo/jobs/{id}/cancel`, `GET /api/v1/demo/jobs/{id}/runs`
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
