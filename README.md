# Enterprise Pure-Rust Application Scaffold

A purely containerized, 100% free open-source, libraries-first **Rust monorepo** with microservice architecture, enforced connection pooling, ML flows, dedicated secret management, event streaming, hybrid single-machine database, Redis-compatible caching, isolated ingress/egress containers, CodeGraph intelligence, Beads tracking, and multi-agent lifecycle enforcement (Pi, Codex, Claude Code, Antigravity, GitHub Copilot).

## Architecture at a Glance

```mermaid
flowchart LR
  Client --> Ingress["Ingress (Caddy 2)"]
  Ingress --> API["api-gateway (Axum + OpenAPI 3.1)"]
  Ingress --> ML["ml-service (Rust ML Flows)"]
  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Cache["Valkey 8 (Redis RESP3)"]
  API --> NATS["NATS JetStream"]
  API --> OpenBao["OpenBao (Secrets)"]
  NATS --> Worker["event-worker (Batched WritePool)"]
  Worker --> DB
  API --> Egress["Egress (Envoy Forward Proxy)"]
  ML --> Egress
```

## Quick Start (Zero Host Toolchain Dependency)

Only Docker (with Compose v2) is required on the host:

```bash
make bootstrap        # Copies .env.example -> .env and starts the full stack
make check            # Runs arch, docs, lifecycle, fmt, clippy, deny, and tests in container
make codegraph-init   # Builds CodeGraph AST index inside tools container
make beads-ready      # Lists ready Beads tasks inside tools container
```

Key endpoints (through the Caddy ingress container):
- Health: `http://127.0.0.1:8080/healthz` and `/readyz`
- Metrics: `http://127.0.0.1:8080/metrics`
- API Gateway OpenAPI 3.1: `http://127.0.0.1:8080/openapi.json`
- ML Service OpenAPI 3.1: `http://127.0.0.1:8080/openapi/ml.json`

## Documentation Hub
See [docs/README.md](docs/README.md) for the complete documentation index, ADRs, RFCs, specs, wiki, lifecycle rules, and templates.
