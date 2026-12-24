# Changelog

All notable changes to this project are documented in this file following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and Semantic Versioning.

## [Unreleased]

### Added
- **Non-destructive `.env` Sync:** Added `cargo factory env-sync [--check] [--require-env]`, wired into `bootstrap.sh`, `init-project.sh`, `doctor`, `Makefile`/`justfile`, and `arch-tests` (`env_example_covers_all_app_config_fields`).
- **Durability & Resilience Hardening:** Startup retries in `DbPool::connect` / `QueuePool::connect`, `no_proxy` bypass in `HttpClientPool`, production rejection of all 5 default dev secrets, transactional `insert_telemetry_batch`, JetStream DLQ routing in `event-worker`, stale `running` job recovery + graceful scheduler shutdown in `app-jobs`, `SIGTERM` + `SIGINT` `app_http::shutdown_signal`, login `RateLimiter`, `DefaultBodyLimit` (2 MiB), and security headers (`nosniff`, `no-store` on `/api/*`).
- **Docker & Backup Hardening:** `x-logging` rotation, `cap_drop: [ALL]`, `no-new-privileges:true`, `stop_grace_period: 30s`, `blobs_data` volume mounted at `/data/blobs` and included in `backup.sh`/`restore.sh`, and healthchecks on `ingress`, `egress`, and `grafana`.
- **UI & CI Parity:** Typed `api.*` helpers for `ScaffoldDemoView` and `scaffold_demo` in `/api/v1/meta`, CI OpenAPI drift check, CI `ui-build` job, `scaffold-demo` Docker matrix build, and pure-POSIX `init-project.sh --demo`.
- **Docs & Mermaid Enforcement:** Upgraded `scripts/check-docs.sh` to enforce `#`/`##` headings, balanced code fences, valid relative links, and detailed Mermaid diagrams across 13 core docs; enriched documentation and synced all agent rule mirrors.

### Removed
- Untracked stray `.unipi/config/settings-version.json` and `ui/tsconfig.tsbuildinfo` and ignored `.unipi/` in `.gitignore`.

## [0.1.0] - 2026-12-23

### Added
- Initial pure-Rust monorepo workspace (`crates/*` foundation libraries + `services/*` microservices).
- Enforced connection pooling hub (`app-pools`) covering DB, Redis/Valkey, HTTP egress, NATS JetStream, async concurrency, batched writes, and async structured logging guard.
- OpenBao KVv2 secret manager integration (`app-secrets`), SeaORM migrations (`app-migrations`), pooled Valkey cache (`app-cache`), JetStream event bus (`app-events`), OpenAPI 3.1 HTTP helpers (`app-http`), and modular ML flow crate (`app-ml`).
- Solo Autonomous Software Factory Phases 1–4: `crates/xtask` (`cargo factory`), `crates/arch-tests`, `app-jobs`, `app-auth`, `app-storage`, `app-notify`, `app-resilience`, `scaffold-demo`, opt-in `--profile obs` & `--profile llm`, `Factory Studio` UI, `visual-qa.sh`, and `evals/`.
- Full Docker Compose stack with isolated `internal: true` network, Caddy 2 ingress, Envoy egress forward proxy, PostgreSQL 17 + pgvector, Valkey 8, NATS JetStream, OpenBao, and containerized `tools` environment (Rust, clippy, rustfmt, cargo-deny, CodeGraph, Beads).
- Multi-agent lifecycle enforcement for Pi, Codex, Claude Code, Antigravity, and GitHub Copilot.
- Complete documentation, ADR, RFC, SPEC, Wiki, and template suite with automated enforcement scripts.
