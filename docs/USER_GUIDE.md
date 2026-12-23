# User Guide

Interact exclusively through the **Caddy ingress container** (`http://127.0.0.1:8080` by default):

- **Health & Readiness:** `GET /healthz`, `GET /readyz`
- **Prometheus Metrics:** `GET /metrics`
- **Items API:** `GET /api/v1/items`, `POST /api/v1/items`, `GET /api/v1/items/{id}`, `DELETE /api/v1/items/{id}`
- **ML Service API (proxied via `/ml`):** `GET /ml/api/v1/models`, `POST /ml/api/v1/embed`, `POST /ml/api/v1/similarity`
- **OpenAPI 3.1 Specs:** `GET /openapi.json`, `GET /openapi/ml.json`
