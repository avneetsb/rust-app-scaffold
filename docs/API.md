# API Reference (OpenAPI 3.1)

All HTTP microservices emit live OpenAPI 3.1 JSON generated directly from Rust types via `utoipa`:

- `api-gateway`: `GET /openapi.json`
- `ml-service`: `GET /openapi/ml.json` (or `GET /ml/openapi.json`)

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
