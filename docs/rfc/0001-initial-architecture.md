# RFC-0001: Initial Pure-Rust Enterprise Platform Architecture

- **Status:** Accepted
- **Date:** 2026-12-23

## Summary
Establish a containerized, 100% free open-source pure-Rust monorepo with reusable foundation crates (`crates/*`), thin microservices (`services/*`), enforced pooling, isolated ingress/egress, CodeGraph, Beads, and multi-agent lifecycle governance.

## Key Outcomes
- Crates-first DAG preventing cross-service coupling.
- Single-machine hybrid PostgreSQL 17 + pgvector stack with export scripts.
- Drop-in OSS replacements (Valkey, OpenBao, NATS JetStream, Caddy, Envoy).
- Automated checks via `scripts/check-architecture.sh`, `check-docs.sh`, `check-lifecycle.sh`, and `cargo-deny`.
