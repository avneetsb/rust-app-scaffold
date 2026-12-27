# AGENTS.md — Canonical Agentic Engineering Rules

This file is the single source of truth for **all** coding agents working in this repository
(Pi, Codex, Claude Code, Antigravity, GitHub Copilot, and future agents).

## 0. Fast Context Bootstrap (Software Factory)
Before starting work, read:
1. [docs/context/PROJECT_CONTEXT.md](docs/context/PROJECT_CONTEXT.md) — live map of crates, services, DB, routes, and metrics.
2. [docs/context/DECISION_LEDGER.md](docs/context/DECISION_LEDGER.md) — compact history of *why* decisions were made.
3. [docs/context/PITFALLS_LEDGER.md](docs/context/PITFALLS_LEDGER.md) — solved bugs so agents never repeat past mistakes.
4. For small/local models or barebones harnesses: run `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST Context v4), run `cargo factory graph --symbol <name>` for blast radius, apply targeted edits via `cargo factory patch`, connect the 21-tool MCP v3 server (`./scripts/mcp-stdio.sh`, `.mcp.json`), consult `.agent/cards/*.md`, and verify with `./scripts/policy-proxy.sh --base origin/main && cargo factory verify --json` (Verifier v4, Clippy JSON, read-only OpenAPI drift, `cargo-deny`, AST migrations + repair hints).

Use risk-tiered tracks from [docs/factory/SOFTWARE_FACTORY.md](docs/factory/SOFTWARE_FACTORY.md)
(Tier 1 Fast / Tier 2 Standard / Tier 3 Architectural) so trivial edits avoid unnecessary gates.
Follow [docs/factory/HEXAGONAL_ARCHITECTURE.md](docs/factory/HEXAGONAL_ARCHITECTURE.md) (Domain → Ports → Adapters → Driving Surfaces).

## 1. Non-Negotiable Architecture Rules
- **Pure Rust + Containerized Only:** Zero host machine toolchain dependencies. Everything builds,
  lints, tests, indexes, and runs via Docker (`compose.yaml` + `compose.tools.yaml`).
- **Free Open-Source Only:** No paid, freemium, BSL, SSPL, or RSAL dependencies. Verify with `cargo deny`.
- **Libraries & Helpers First (DRY / KISS / YAGNI / SOLID):** Shared logic lives in `crates/*`.
  Microservices under `services/*` are thin composition layers and MUST NOT import each other.
- **Enforced Connection Pooling:** Never construct raw DB, Redis, HTTP, NATS, log, or unbounded
  async/write clients outside `crates/app-pools`. Enforced by `./scripts/check-architecture.sh`.
- **ORM & Migrations Only:** All schema changes go through `crates/app-migrations` (SeaORM) and
  entity operations go through `crates/app-db`.
- **OpenAPI 3.1 Compliance:** Every HTTP route must carry `utoipa` annotations and update `/openapi.json`.
- **Graceful Error Handling & Async Logging:** No `unwrap`, `expect`, `panic`, or `dbg!` in production
  code. Use `AppError` / `AppResult`, structured `tracing` events, and redacted `SecretString`.
- **No Redundancy:** ALWAYS query CodeGraph (`codegraph query/explore/impact`) BEFORE creating any
  new type, helper, crate, or endpoint. Extend existing reusable components instead of duplicating.
- **UI Design System (`shadcn/ui` + AllShadcn):** Frontend components live in `ui/src/components/ui`
  built on [shadcn/ui](https://github.com/shadcn-ui/ui). When a component is not in base shadcn/ui,
  search [AllShadcn](https://allshadcn.com/) before authoring custom primitives.
- **Dynamic Naming:** Never hardcode monorepo or microservice names in Docker containers, logs, or
  OpenAPI titles. Always configure via `PROJECT_NAME` and `<SERVICE>_NAME` (or `./scripts/init-project.sh`).
- **Automatic Observability & Distributed Tracing:** Every HTTP microservice MUST wrap its Axum
  router with `app_http::observe_router` (which also enforces body limits, security headers, and
  correlation IDs), expose `/metrics`, export OTLP traces via `app_telemetry::init` when
  `OTEL_EXPORTER_OTLP_ENDPOINT` is set (`--profile obs`), and register a scrape target in
  `infra/observability/prometheus/prometheus.yml`.
- **Solo Factory Platform Crates:** Always reuse `app-auth` (enforced on all `/api/*` routes in
  all environments), `app-jobs` (durable background & scheduled jobs with stale-lock recovery),
  `app-storage` (`BlobStore` / `LocalFsBlobStore` on `blobs_data`), `app-notify` (optional ntfy/webhook
  alerts), `app-resilience` (`RateLimiter`, `CircuitBreaker`, idempotency keys), `app-llm`, `app-io`,
  `app-audit`, and `app-webhooks` (dedicated `WEBHOOK_SIGNING_SECRET`, never `OWNER_API_KEY`).
- **Strict PR-Only Governance & Toolchain Pin Sync:** `main` is strictly protected with zero admin
  bypass (`infra/github/main-ruleset.json`, squash-only linear history) and immutable `refs/tags/v*`
  release tags. Never commit or push directly to `main`; use `cargo factory tx begin <slug> --from-origin`
  -> `cargo factory tx pr <slug> --title "..."` -> `cargo factory tx gc`. Editing protected guardrail
  files (`deny.toml`, `clippy.toml`, `rust-toolchain.toml`, `scripts/check-*.sh`, `scripts/policy-proxy.sh`,
  `.githooks/*`, `crates/arch-tests/*`, `crates/xtask/src/{verify,migrations_lint,main,tx}.rs`,
  `crates/xtask/Cargo.toml`, `.github/workflows/*`, `infra/github/*`) requires
  `allow-guardrail-change` label or repo owner `Guardrail-Change: <reason>` in the PR body. Keep
  `rust-toolchain.toml` (`1.100.1`), Dockerfiles, and CI workflow pins synchronized.
- **Profiles & `.env` Sync:** Keep core runtime lean; observability runs via `--profile obs`
  (`make up-obs`) and local LLM inference via `--profile llm` (`make up-llm`). Never edit `.env`
  destructively — use `cargo factory env-sync` (and keep `AppConfig` synced with `.env.example`).
- **Docker, Graceful Shutdown & Secret Standards:** Multi-stage non-root images, explicit
  `HEALTHCHECK`, `internal: true` network, `cap_drop: [ALL]`, `no-new-privileges:true`, log
  rotation, `stop_grace_period: 30s`, `app_http::shutdown_signal` (`SIGINT` + `SIGTERM`),
  zero committed secrets, `SecretString` redaction, and OpenBao KVv2 for runtime secrets.
- **Structured Markdown, Mermaid Diagrams & Mandatory Docs Freshness:** Every documentation file MUST use structured headings (`#` + `##`), valid relative links, and balanced code fences; core docs (incl. `docs/ENGINEERING_GUIDELINES.md`) MUST carry detailed Mermaid diagrams (quoted node labels for parentheses/brackets). Whenever code, config, schema, or infra changes, **documentation MUST be updated in the same commit** — enforced automatically by `.githooks/pre-commit`, `./scripts/check-docs-freshness.sh`, and CI.
- **Engineering Guidelines & Pitfall Rules:** Follow [docs/ENGINEERING_GUIDELINES.md](docs/ENGINEERING_GUIDELINES.md) for caching (`get_or_load_json`, TTL jitter, `<= 1 MiB`), pooling (`DB_POOL_MAX_CONNECTIONS <= 64`, no raw clients), SQL transactions, config drift prevention, testing, refactoring, and benchmarking.

## 2. Enforced 18-Stage Agentic Development Lifecycle
Every non-trivial change MUST progress through:
`intake → prd/rfc → analyse → spec → research → formulate → architect → structure → prototype → design → refine → build → test → verify → benchmark → integrate → validate → close (commit & push)`
See [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).

## 3. Beads Project Management & Recursive Task Breakdown
- Use `bd` (Beads) for ALL task tracking, logging, blockers, and decisions. Do not maintain markdown TODO lists.
- Decompose work recursively to unlimited depth until every leaf task is **atomic and implementable in < 5 minutes**.
- Every bead MUST complete research first and contain: `Objective`, `Description`, `Context`,
  `Priority`, `Dependencies`, `Predecessors`, `Impediments`, `Status`, `Activity Log`, `Decisions`,
  and `Definition of Done`. Template: [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md).

## 4. Per-Task Quality Gate
Before closing any bead or opening a PR:
1. Run CodeGraph impact check to confirm zero redundancy and safe call-graph changes.
2. Verify edge cases, graceful errors, async logging, performance, and accuracy.
3. Run `./scripts/check-all.sh` (or `make check` inside the tools container) and `cargo factory verify --json` (Verifier v4 incl. `migrations`, `deny` & read-only `openapi_drift`).
4. If HTTP contracts or `.env.example` changed, run `make contracts` (`openapi-export` + `codegen-ts`) and `make env-sync`.
5. Update required docs (with Mermaid diagrams where required), ADR/RFC/SPEC/CHANGELOG, and `docs/context/PITFALLS_LEDGER.md` when fixing a novel bug.
6. Ship via branch/worktree PR (`cargo factory tx pr`) once approved; never bypass `main` rulesets.
