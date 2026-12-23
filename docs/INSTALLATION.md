# Installation

## Host Requirements
- **Only Docker Engine + Docker Compose v2** is required on the host machine. No Rust, Node, Go, Python, PostgreSQL, Redis, NATS, CodeGraph, or Beads installation is needed on the host.

## Steps
1. Copy environment template: `cp -f .env.example .env`
2. Start the full containerized stack: `make bootstrap` (or `docker compose up -d --build`)
3. Optional: initialize developer tools inside container:
   - `make codegraph-init`
   - `make beads-prime`
4. Verify ingress health: `curl http://127.0.0.1:8080/healthz`
