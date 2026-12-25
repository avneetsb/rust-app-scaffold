# Historical Decision Ledger

## Decision Index

Compact chronological index of *why* architectural decisions were made. Always read this before proposing structural changes so resolved decisions are not accidentally revisited.

| ID | Date | Decision | Rationale | Status |
|----|------|----------|-----------|--------|
| [ADR-0001](../adr/0001-database-stack.md) | 2026-12-23 | PostgreSQL 17 + `pgvector` (+ optional `pg_duckdb`) | Single-machine hybrid OLTP + vector + partitioned time-series + OLAP views + CSV/`pg_dump` export; permissive OSS | Accepted |
| [ADR-0002](../adr/0002-redis-valkey-cache.md) | 2026-12-23 | Valkey 8 (`BSD-3-Clause`) behind DNS `redis:6379` | Redis RESP3 drop-in avoiding RSALv2/SSPLv1 licensing | Accepted |
| [ADR-0003](../adr/0003-openbao-secret-manager.md) | 2026-12-23 | OpenBao (`MPL-2.0`) KVv2 | Dedicated secret manager without BSL restrictions | Accepted |
| [ADR-0004](../adr/0004-nats-jetstream-events.md) | 2026-12-23 | NATS JetStream (`Apache-2.0`) | Lightweight durable queues, pull consumers, DLQ | Accepted |
| [ADR-0005](../adr/0005-ingress-egress-isolation.md) | 2026-12-23 | Caddy 2 ingress + Envoy 1.40 egress on `internal: true` | Explicit network perimeter isolation | Accepted |
| [ADR-0006](../adr/0006-enforced-connection-pooling.md) | 2026-12-23 | Centralized `crates/app-pools` | Prevent unbounded connections, tasks, writes, and log buffers | Accepted |
| `MILESTONE-01` | 2026-12-24 | Dynamic naming (`PROJECT_NAME` + `<SERVICE>_NAME` + `init-project.sh`) | Reusable scaffold with automatic container/image/OpenAPI/log naming | Active |
| `MILESTONE-02` | 2026-12-24 | `shadcn/ui` + `allshadcn.com` design system (`ui/`) | Fast, accessible, MIT OSS UI built purely in Docker | Active |
| `MILESTONE-03` | 2026-12-24 | Prometheus + Grafana + Alertmanager + Tempo + `observe_router` | Automatic API dashboarding, distributed tracing, and provisional demo alerts | Active |
| `MILESTONE-04` | 2026-12-24 | OpenBao `disable_mlock` removed; `\COPY (SELECT ...)` for partitioned tables | Fixes caught during live Docker E2E verification | Active |
| `MILESTONE-05` | 2026-12-24 | `crates/app-jobs` hexagonal background & cron job engine | Durable long-running/scheduled jobs with `FOR UPDATE SKIP LOCKED`, progress, retries, cancel | Active |
| `MILESTONE-06` | 2026-12-24 | Risk-tiered Software Factory (`refresh-context.sh`, `new-feature.sh`) | Full current + historical context without unnecessary gates | Active |
| `MILESTONE-07` | 2026-12-24 | Solo Autonomous Software Factory Phases 1–4 | Opt-in `--profile obs` & `--profile llm`, enforced `app-auth` on `/api/*`, `app-storage`, `app-notify`, `app-resilience`, `cargo factory`, `arch-tests`, OpenAPI/TS codegen, Factory Studio UI | Active |
| `MILESTONE-08` | 2026-12-24 | Resilience, Sync & Flagship Docs Hardening | Non-destructive `env-sync`, `AppConfig` vs `.env.example` test, `SIGTERM` shutdown, JetStream DLQ routing, stale job recovery, transactional batches, login rate limit, `blobs_data` backups, container hardening, Mermaid-validated docs | Active |
| `MILESTONE-09` | 2026-12-25 | Pitfall Enforcement, Dark-Mode Default, CI/Security/Wiki Automation | `deny.toml` (`all-features`, `MPL-2.0`), `app-cache` TTL/jitter/1 MiB cap, PG pool budget (16/max 64), `app-jobs` txns, dark-mode default UI, `check-docs-freshness.sh` + `.githooks/pre-commit`, `ENGINEERING_GUIDELINES.md`, GitHub `lint-infra`/`security`/`wiki-sync`, Dependabot, CODEOWNERS | Active |
| `MILESTONE-10` | 2026-12-25 | Phase 0 Critical Audit Bugfixes & Production Foundations | Fixed `app-jobs` stale cancel + `JoinSet` drain, `event-worker` post-commit ACK + prod scheduler + partition/OLAP jobs + `app-notify`, `app-auth` Argon2id + SHA-256 `ct_eq` + CSRF + `session_version` + `Secure` cookie, `RateLimiter` `429` + bounded eviction, Envoy HTTPS `CONNECT` allowlist, Caddy `forward_auth` ops protection, prod `/api/v1/jobs` & `/api/v1/blobs` & `PUT /api/v1/items`, real `BurnLinearEmbedder`, `pgvector` repo, dynamic `snapshot`/`undo`, marker-based `remove-demo.sh`, OpenAPI TS imports in `api.ts` | Active |
| `MILESTONE-11` | 2026-12-25 | Phase 1 Declarative Full-Stack Vertical-Slice Compiler | Added `specs/schema.json`, `specs/examples/{expense,note}.yaml`, pure-Rust `yaml-rust2` spec parser/validator, idempotent `FACTORY_ANCHOR` + `FACTORY_FILL` engine, full-stack `cargo factory generate` (migration, SeaORM repo, typestate workflow enum, InMemory fake, OpenAPI 3.1 CRUD routes, jobs, `shadcn/ui` view), `scaffold-service`, `scaffold-adapter`, `scaffold-ui-page`, and anchor/schema `arch-tests` | Active |
| `MILESTONE-12` | 2026-12-25 | Phase 2 Small-Model Cognitive Engine | Added `syn` AST Context v2 (`context.rs`), deterministic error fingerprinting & `--repair-hints` verifier (`verify.rs`), atomic Git worktree transactions (`tx.rs`), zero-dep stdio MCP server exposing 7 tools (`mcp.rs`), 2-strike escalation loop (`scripts/agent-loop.sh`), compile-tested `docs/exemplars/*.md` (`app-testkit/tests/exemplars.rs`), `.harnesses/` v2 + `mcp.json`, and 15-task `evals/` v2 (incl. 4 pitfall traps) | Active |
