# Changelog

All notable changes to this project are documented in this file following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and Semantic Versioning.

## [0.1.0] - 2026-12-23

### Added
- Initial pure-Rust monorepo workspace (`crates/*` foundation libraries + `services/*` microservices).
- Enforced connection pooling hub (`app-pools`) covering DB, Redis/Valkey, HTTP egress, NATS JetStream, async concurrency, batched writes, and async structured logging guard.
- OpenBao KVv2 secret manager integration (`app-secrets`), SeaORM migrations (`app-migrations`), pooled Valkey cache (`app-cache`), JetStream event bus (`app-events`), OpenAPI 3.1 HTTP helpers (`app-http`), and modular ML flow crate (`app-ml`).
- Full Docker Compose stack with isolated `internal: true` network, Caddy 2 ingress, Envoy egress forward proxy, PostgreSQL 17 + pgvector, Valkey 8, NATS JetStream, OpenBao, and containerized `tools` environment (Rust, clippy, rustfmt, cargo-deny, CodeGraph, Beads).
- Multi-agent lifecycle enforcement for Pi, Codex, Claude Code, Antigravity, and GitHub Copilot.
- Complete documentation, ADR, RFC, SPEC, Wiki, and template suite with automated enforcement scripts.
