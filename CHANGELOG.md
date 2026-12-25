# Changelog

All notable changes to this project are documented in this file following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and Semantic Versioning.

## [Unreleased]

## [1.0.0] - 2026-12-25

### Changed (Phase E — Complete Documentation, Agent Mirrors & GitHub Wiki Refresh)
- **Root & Core Docs:** Refreshed `README.md` (23 workspace crates / 6 microservices, `Rust 1.100.1`, updated Mermaid architecture diagram), `docs/context/PROJECT_CONTEXT.md`, `docs/CI_CD_SETUP.md`, `docs/CONFIGURATION.md`, `docs/API.md`, `docs/TESTING.md`, `docs/USER_GUIDE.md`, `docs/USAGE.md`, `docs/TOOLS_AND_TECH_STACK.md`, and `docs/ROADMAP.md`.
- **Agent Rules & Harnesses:** Synced `AGENTS.md`, `CLAUDE.md`, `.github/copilot-instructions.md`, `.pi/rules.md`, `.codex/instructions.md`, `.antigravity/rules.md`, `.harnesses/mcp.json` (14 tools), and `.harnesses/{pi,deepseek,openhands}/*` with strict PR-only rulesets, `cargo factory tx`, Verifier v3, and `Guardrail-Change:` policy.
- **Complete GitHub Wiki:** Refreshed all existing `docs/wiki/*.md` pages and added 3 new pages (`Factory-Studio-and-Blueprints.md`, `Production-Solo-Ops-and-GHCR.md`, `Git-Workflow-and-Branch-Governance.md`) synced automatically via `wiki-sync.yml`.

### Added (Phase D — Software Factory v3)
- **AST Context v3 & New Micro-Cards:** Upgraded `crates/xtask/src/context.rs` to preserve the `DECISION_LEDGER.md` header plus newest 12 rows, rank up to 5 direct `app-*` dependencies across all `src/**/*.rs` files, and route `.agent/cards/add-integration.md` and `.agent/cards/worktree-pr.md`.
- **Verifier v3 & `check-all.sh` Parity:** Added `migrations` and `openapi_drift` checks plus 5 new repair hints (`DYN_COMPAT`, `TYPE_MISMATCH`, `MIGRATION_DESTRUCTIVE`, `OPENAPI_DRIFT`, `TOO_MANY_LINES`) to `crates/xtask/src/verify.rs` and added `cargo factory check-migrations` to `scripts/check-all.sh`.
- **14-Tool MCP Server & Hardened `agent-loop.sh` v2:** Expanded `crates/xtask/src/mcp.rs` from 7 to 14 tools (`factory_check_migrations`, `factory_env_sync`, `factory_openapi_export`, `factory_policy_check`, `factory_tx_begin`, `factory_tx_pr`, `factory_tx_abort`) and upgraded `scripts/agent-loop.sh` with automatic protected-file revert, deterministic `RUSTFMT`/`ENV_SYNC` auto-fixers, and `--open-pr`/`--auto-merge`.
- **Plain-English AI Spec Drafter:** Added `POST /api/v1/studio/specs/draft` in `services/factory-control` (`app-llm` with deterministic validated YAML fallback) and wired it into `FactoryStudioView.tsx`.
- **UI Audit, Trash Restore & Export Controls:** Exposed `GET /api/v1/items/export` (CSV/JSON/NDJSON), `GET /api/v1/audit`, `GET /api/v1/trash`, and `POST /api/v1/trash/{id}/restore` in `ui/src/lib/api.ts` and the Items tab of `ui/src/App.tsx`.
- **Parity, Evals, `arch-tests` & Action Upgrades:** Synced `Makefile` and `justfile` (`tx-pr`, `tx-sync`, `tx-gc`, `up-studio`, `up-ghcr`, `up-prod-*`, `cut-release`, `restore-drill`, `deploy-solo`, `check-migrations`, `new-app-instance`), expanded `evals/tasks.json` to 22 tasks, added 2 `arch-tests` (30 total), and bumped deprecated Node 20 GitHub Actions tags (`upload-sarif@v4`, `build-push-action@v7`, `setup-buildx-action@v4`, `setup-qemu-action@v4`).

### Added (Phase C — Strict GitHub Rulesets & Worktree/PR Governance)
- **Declarative GitHub Rulesets:** Added `infra/github/main-ruleset.json` (PR-only, zero bypass actors, squash-only, linear history, strict `CI Gate` + `Dependency, Secret & Posture Audit` + `PR Hygiene & Guardrail Check`) and `infra/github/tag-ruleset.json` (immutable `refs/tags/v*`), plus idempotent `scripts/apply-branch-protection.sh`.
- **Local Hooks & Hardened Policy Proxy:** Blocked direct commits on `main` in `.githooks/pre-commit`, added `.githooks/pre-push` (blocks pushes to `main`, validates branch prefixes, invokes `policy-proxy.sh`), hardened `scripts/policy-proxy.sh` (safe line reading, untracked file checks, expanded protected paths), and updated `make install-hooks`.
- **PR Hygiene CI & PR-Native `cargo factory tx`:** Added `.github/workflows/pr-hygiene.yml`, extended `cargo factory tx` with `begin --from-origin`, `commit --allow-local-main` guard, `pr`, `sync`, and `gc`, added `arch-tests::github_rulesets_and_hooks_enforce_worktree_pr_flow` (28 total), and refreshed [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md) with Mermaid diagram.
- **Workflow Action Pin Fixes:** Pinned `aquasecurity/trivy-action@v0.36.0` in `.github/workflows/security.yml` and `snok/container-retention-policy@v3.1.0` in `.github/workflows/ghcr-cleanup.yml`.

### Added (Phase B — Fast BuildKit Builds, GHCR Packages & Automated Releases)
- **BuildKit Cache Mounts & OCI Labels:** Added BuildKit registry/git/target cache mounts to `infra/docker/Dockerfile.rust` and OCI metadata labels across all 4 Dockerfiles (`Dockerfile.rust`, `Dockerfile.tools`, `infra/db/Dockerfile`, `ui/Dockerfile`).
- **`CI Gate` & Trivy Scanning:** Switched CI `docker-build` to Buildx GHA caching, added single `CI Gate` aggregator job for stable branch protection, and added Trivy filesystem/IaC SARIF scanning to `.github/workflows/security.yml`.
- **Multi-Arch GHCR Release Pipeline:** Upgraded `.github/workflows/release.yml` to verify gates, publish 8 multi-arch (`amd64` + `arm64`) images to `ghcr.io` with SPDX SBOM, SLSA provenance attestations, and keyless Cosign signatures, and create GitHub Releases with changelog notes + OpenAPI contract archives; added monthly `.github/workflows/ghcr-cleanup.yml`.
- **Zero-Compile Pull & Release Helper:** Added `compose.ghcr.yaml` (`make up-ghcr`), `GHCR_OWNER`/`GHCR_REPO`/`APP_VERSION` in `.env.example`, `--pull`/`--version` flags in `scripts/deploy-solo.sh`, `scripts/cut-release.sh`, and updated [docs/RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md).

### Fixed (Phase A — Codebase Bugfixes & Runtime Hardening)
- **Cache Metrics:** Removed duplicate `cache_ops_total{op="get"}` increments in `app_cache::get_or_load_json` (recorded solely inside `CacheStore` adapters).
- **Retention, Trash Purge & Backpressure NAK (`event-worker` + `app-pools`):** Added `WritePool::submit_or_return` so backpressure timeouts cleanly NAK JetStream messages with delay; extended `sys.ensure_partitions` to drop partitions older than `TELEMETRY_RETENTION_DAYS`; scheduled daily `sys.purge_expired_trash`; wired graceful shutdown into `event-worker`'s `/healthz` + `/metrics` listener.
- **Export Pagination & Secret Isolation (`api-gateway`):** Paginated `GET /api/v1/items/export` (up to 10,000 rows) with `X-Exported-Rows` and `Content-Disposition`; added dedicated `WEBHOOK_SIGNING_SECRET` so webhook verification never falls back to `OWNER_API_KEY`.
- **OpenBao Hydration & Alert Hygiene:** Wired `hydrate_config_secrets` into `ml-service`, `event-worker`, and `factory-control`; moved `ProvisionalDemoHeartbeat` inside `# DEMO_BEGIN..# DEMO_END` in `infra/observability/prometheus/alerts.yml`.
- **Toolchain Pin Sync:** Pinned `rust-toolchain.toml` (`1.100.0`), `infra/docker/Dockerfile.rust` (`rust:1.100-slim-bookworm`), and `infra/docker/Dockerfile.tools` (`rust:1.100-bookworm`) together with CI (`dtolnay/rust-toolchain@master`), eliminating runtime toolchain downloads; enforced by `arch-tests::docker_and_toolchain_versions_match` (27 total).

### Added (Phase 6 — Solo Power-User Polish)
- **Migration Safety Analyzer:** Added `cargo factory check-migrations` (`crates/xtask/src/migrations_lint.rs`) and CI gate flagging destructive SQL in `up()` while permitting reversible `DROP TABLE` in `down()`.
- **Portable Data Bridge (`crates/app-io`):** Added RFC 4180 CSV, JSON, and NDJSON import/export helpers, Parquet/DuckDB column schema inference, and `GET /api/v1/items/export`.
- **Immutable Audit Log & Trash Bin (`crates/app-audit` + `m0006`):** Added `audit_logs` + `trash_bin` migration (`m0006_create_audit_logs`), `AuditStore` (`SeaOrmAuditStore`, `InMemoryAuditStore`), item mutation auditing + 30-day soft-delete snapshots, `GET /api/v1/audit`, `GET /api/v1/trash`, and `POST /api/v1/trash/{id}/restore`.
- **Signed Webhook Connectors (`crates/app-webhooks`):** Added constant-time replay-protected HMAC-SHA256 verification (`POST /api/v1/webhooks/verify`) and retrying circuit-broken `PooledWebhookDispatcher` over `HttpClientPool`.
- **PWA Offline Shell & Multi-App Pack:** Added `manifest.webmanifest`, `icon.svg`, safe `/sw.js` (bypassing `/api/*` and ops routes), offline banner in `App.tsx`, `scripts/new-app-instance.sh`, 2 new `arch-tests` (26 total), and [docs/POWER_USER_TOOLKIT.md](docs/POWER_USER_TOOLKIT.md).

### Added (Phase 3 — Interactive Factory Studio & Self-Healing Control Plane)
- **Shared Compiler Library (`crates/xtask/src/lib.rs`):** Exported `anchors`, `compiler`, and `spec` (with `parse_spec_yaml`) so CLI and control plane share one deterministic engine.
- **`services/factory-control` (`--profile studio`):** Added opt-in localhost-only (`127.0.0.1:3099`) authenticated OpenAPI 3.1 control plane (strictly refused when `APP_ENV=production`, zero `docker.sock`) providing status, Blueprint Gallery, spec dry-run preview/apply (`FACTORY_ALLOW_WRITE` gated), pure-Rust Time Machine scanner, plain-English incidents, safe self-heal actions (`recover_stale_jobs`, `cancel_job`, `test_notification`, `test_llm`), and redacted integrations overview.
- **Blueprints & Interactive UI:** Added `specs/examples/habit.yaml` and `specs/examples/inventory.yaml`, generated `contracts/openapi/factory-control.json` + `ui/src/generated/factory-control.d.ts`, wired typed `api.studio*` helpers in `ui/src/lib/api.ts`, and upgraded `FactoryStudioView.tsx` with graceful offline fallback.
- **Infra, CI, `arch-tests` & Docs:** Added `compose.studio.yaml`, dev-only `/studio-api/*` Caddy route, Prometheus scrape target, `make up-studio`, CI matrix/validate/yamllint entries, 2 new `arch-tests` (24 total), and [docs/FACTORY_STUDIO.md](docs/FACTORY_STUDIO.md).

### Added (Phase 4 — Production Single-Owner Operations)
- **Production Overlay & Dual Access Profiles:** Added `compose.prod.yaml` (`APP_ENV=production`, `restart: always`, CPU/memory `limits`, `read_only` + `tmpfs`), opt-in `--profile tailnet` (`infra/prod/tailscale-serve.json`), and opt-in `--profile public` (`infra/ingress/Caddyfile.prod` with Let's Encrypt TLS + HSTS + `forward_auth`).
- **Hexagonal LLM Port (`crates/app-llm`):** Added `LlmClient` trait with `OllamaLlmClient`, `OpenAiCompatibleLlmClient`, `AnthropicLlmClient`, `ResilientLlmClient` (`RateLimiter` + `CircuitBreaker`), and `InMemoryLlmClient` strictly over `HttpClientPool` (`ollama` added to `no_proxy`).
- **Alertmanager Forwarding:** Extracted shared `app_notify::build_notifier`, accepted `Authorization: ApiKey` in `app-auth::require_auth`, added `POST /api/v1/alerts/webhook` in `api-gateway`, and wired `infra/observability/alertmanager/alertmanager.yml` to forward alerts into `app-notify`.
- **Backup, Restore Drill & Solo Deploy:** Enhanced `scripts/backup.sh` with `BACKUP_OUT_DIR`, `.sha256` manifests, and optional encrypted containerized `rclone` off-machine sync; added `scripts/restore-drill.sh` (ephemeral `tmpfs` Postgres verification) and `scripts/deploy-solo.sh` (pre-deploy snapshot, `:rollback` image tags, healthcheck gate, auto-rollback).
- **Fitness Tests, CI & Docs:** Added `compose_prod_hardens_resources_and_profiles` and `prod_caddyfile_enforces_hsts_and_forward_auth` to `arch-tests` (22 total), validated `compose.prod.yaml` in `.github/workflows/ci.yml`, added `Makefile` targets (`up-prod-tailnet`, `up-prod-public`, `restore-drill`, `deploy-solo`), and added [docs/PRODUCTION_OPS.md](docs/PRODUCTION_OPS.md).

### Added (Phase 5 — Automated Quality, Property Tests, Ephemeral Integration & Benchmarks)
- **Property-Based Tests (`proptest`):** Added `tests/props.rs` suites across `app-core`, `app-ml`, `app-storage`, and `app-resilience`.
- **Ephemeral Real-Container Integration Stack:** Added `compose.test.yaml` (`tmpfs`-backed Postgres 17 + `pgvector`, Valkey 8, NATS JetStream), `crates/app-testkit/tests/integration_ephemeral.rs` (including `up -> down -> up` migration reversibility and mid-run cancel tx proof), and `scripts/run-integration-tests.sh` (`make test-integration`).
- **Benchmarks & Load Smoke:** Added Criterion benchmarks in `app-cache`, `app-resilience`, and `app-auth`, plus containerized HTTP load smoke runner `scripts/load-smoke.sh` (`make load-smoke`).
- **Visual QA v2 + A11y:** Upgraded `scripts/visual-qa.sh` with WCAG/A11y invariant checks across desktop/mobile/dark/light/tabs and JSON reporting (`.snapshots/screenshots/qa-report.json`).
- **`arch-tests` v2 & CI Hardening:** Added `every_utoipa_path_handler_is_wired_into_router`, `no_unbounded_select_star_without_limit`, and `compose_test_uses_tmpfs_and_isolated_ports` (20 total); added `compose.test.yaml`, `evals/run-eval.sh`, and a CI `remove-demo.sh --apply` smoke check to `.github/workflows/ci.yml`.

### Added (Phase 2 — Small-Model Cognitive Engine)
- **AST Context v2 (`crates/xtask/src/context.rs`):** `syn`-powered public signature extraction (bodies stripped), 1-hop direct `app-*` trait resolution, keyword-matched `.agent/cards/` & `docs/exemplars/`, ranked `PITFALLS_LEDGER.md` entries, `--json` output, and strict token budget enforcement.
- **Repair-Hint Verifier (`crates/xtask/src/verify.rs`):** Added line-number-agnostic FNV-1a `error_fingerprint` and deduplicated actionable `repair_hints` (`--repair-hints` flag in text mode; always included in `--json`).
- **Worktree Transactions & MCP Server (`tx.rs`, `mcp.rs`):** Added atomic `.factory-tx/<slug>` Git worktree transactions (`begin`/`status`/`commit`/`abort`) and zero-dependency stdio JSON-RPC 2.0 MCP server (`cargo factory mcp`, 7 tools, `.harnesses/mcp.json`).
- **2-Strike Loop, Exemplars & Evals v2:** Added `scripts/agent-loop.sh` (automatic escalation after 2 identical fingerprints), compile-tested golden exemplars (`crates/app-testkit/tests/exemplars.rs` + `docs/exemplars/*.md`), updated `.harnesses/{pi,deepseek,openhands}/` v2, expanded `evals/tasks.json` to 15 tasks (incl. 4 pitfall traps) with batch `--all`/`--tier`/`--report` support in `evals/run-eval.sh`, added 2 `arch-tests`, and added [docs/COGNITIVE_ENGINE.md](docs/COGNITIVE_ENGINE.md).

### Added (Phase 1 — Declarative Full-Stack Vertical-Slice Compiler)
- **Spec Schema & Examples:** Added `specs/schema.json` (JSON Schema Draft 2020-12) and validated personal-app examples `specs/examples/expense.yaml` (typestate workflow + enum + cron job + `tsvector` search) and `specs/examples/note.yaml` (`tsvector` + `pgvector`).
- **Compiler Engine (`crates/xtask`):** Added modular `spec.rs` (`yaml-rust2` YAML/JSON parser + validator), `anchors.rs` (idempotent `FACTORY_ANCHOR` injection + `FACTORY_FILL_BEGIN/END` preservation), and `compiler.rs` (`validate-spec`, `generate`, `scaffold-service`, `scaffold-adapter`, `scaffold-ui-page`, and `scaffold-entity --full-stack`).
- **Auto-Discovery & Anchors:** Added `FACTORY_ANCHOR` markers across workspace, DB, migrations, jobs, API gateway, UI, Compose, Caddy, Prometheus, and docs; upgraded `openapi-export` to auto-discover every `--dump-openapi` service; added `arch-tests` for anchor integrity and example specs.
- **Docs & Micro-Card:** Added [docs/SPEC_COMPILER.md](docs/SPEC_COMPILER.md) (with Mermaid flowchart), `.agent/cards/spec-to-feature.md`, `Makefile`/`justfile` `validate-spec` & `generate` targets, and synced all indexes/ledgers.

### Fixed & Added (Phase 0 — Critical Audit Fixes & Production Foundations)
- **Auth & Rate Limiting:** Added real Argon2id (`OWNER_PASSWORD_HASH` + `cargo factory hash-password`) alongside dev `OWNER_PASSWORD`, SHA-256 pre-hashed `ct_eq`, `AUTH_SESSION_VERSION` revocation, production `; Secure` cookie flag, CSRF `Origin` checks, bounded `RateLimiter` eviction (`max_entries = 10_000`), and HTTP `429 Too Many Requests` with `Retry-After`.
- **Event & Job Durability:** Switched `event-worker` to post-commit JetStream ACKs (`PendingEvent` in `WritePool`), wired `app-notify` DLQ alerts, moved production `JobEngine` scheduler into `event-worker` with `sys.ensure_partitions` and `sys.refresh_olap_views`, fixed stale mid-run cancellation via `SELECT ... FOR UPDATE`, and added permit-bounded claiming + `JoinSet` 25s shutdown drain.
- **Production API & Storage/ML:** Added `PUT /api/v1/items/{id}`, `GET/POST /api/v1/jobs`, `/api/v1/blobs`, `get_or_load_json` + `jittered_ttl` in `api-gateway`, `ItemEmbeddingRepository` (`pgvector` `<=>`), real `#[cfg(feature = "burn")] BurnLinearEmbedder`, OpenBao single-flight caching + `hydrate_config_secrets`, and dynamic `infra/db/export.sh`.
- **Edge Security & Tooling:** Enabled Envoy HTTPS `CONNECT` tunneling with explicit allowlist, gated `/metrics`, `/prometheus/*`, and `/alerts/*` via Caddy `forward_auth`, defaulted Grafana anonymous access to `false`, fixed `cargo factory snapshot`/`undo` dynamic DB credentials + real DB restore, upgraded `cargo factory verify` + slug validation/auto-registration, converted `remove-demo.sh` to marker-based removal, switched `ui/src/lib/api.ts` to `@/generated/` types, fixed `App.tsx` `Promise.allSettled` partial-outage resilience, upgraded authenticated dark/light `scripts/visual-qa.sh`, and replaced unsafe `eval` in `evals/run-eval.sh`.

### Added
- **Engineering Guidelines & Pitfall Enforcement:** Added [docs/ENGINEERING_GUIDELINES.md](docs/ENGINEERING_GUIDELINES.md) covering all 10 pitfall areas with Mermaid diagrams and enforcement matrix; expanded `crates/arch-tests`, `scripts/check-architecture.sh`, and `Cargo.toml` Clippy lints (`todo`, `unimplemented`, `await_holding_lock`, `exit` denied; `large_futures` warned).
- **Caching & Durability Fixes:** Added `get_or_load_json`, `jittered_ttl` (±10%), `MAX_CACHE_VALUE_BYTES` (`1 MiB`), positive-TTL validation, `cache_ops_total` metrics, and TTL eviction in `InMemoryCache` (`crates/app-cache`); capped `db_pool_max_connections <= 64` (default `16`) and required non-zero pool timeouts/TTLs; added `GRAFANA_ADMIN_USER` to `.env.example`/`compose.yaml`; wrapped `SeaOrmJobStore::mark_completed` & `mark_failed` in SeaORM transactions.
- **Automated Documentation Freshness:** Added `scripts/check-docs-freshness.sh` (structural + `--staged`/`--range` change-coupled checks) and `.githooks/pre-commit` (`make install-hooks`, auto-wired in `bootstrap.sh`).
- **Dark-Mode Default UI:** Defaulted UI theme to dark mode via `<html lang="en" class="dark">`, anti-FOUC inline script in `ui/index.html`, and `localStorage` persistence in `ui/src/App.tsx`; removed hardcoded login username default.
- **GitHub Checks, Security & Remote Wiki:** Fixed `deny.toml` (`all-features = true`, `MPL-2.0`); upgraded actions to `v7` (Node 24); added `lint-infra` (`shellcheck`, `yamllint`, `hadolint`) and `benches` check to `ci.yml` (exempting automated `dependabot[bot]` PRs from doc-change coupling while keeping structural checks active); added `security.yml`, `wiki-sync.yml`, `dependabot.yml`, `CODEOWNERS`, and complete remote wiki source pages under `docs/wiki/`.
- **Non-destructive `.env` Sync:** Added `cargo factory env-sync [--check] [--require-env]`, wired into `bootstrap.sh`, `init-project.sh`, `doctor`, `check-all.sh`, and `arch-tests` (`env_example_covers_all_app_config_fields`).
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
