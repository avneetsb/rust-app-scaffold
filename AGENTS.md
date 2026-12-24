# AGENTS.md — Canonical Agentic Engineering Rules

This file is the single source of truth for **all** coding agents working in this repository
(Pi, Codex, Claude Code, Antigravity, GitHub Copilot, and future agents).

## 0. Fast Context Bootstrap (Software Factory)
Before starting work, read:
1. [docs/context/PROJECT_CONTEXT.md](docs/context/PROJECT_CONTEXT.md) — live map of crates, services, DB, routes, and metrics.
2. [docs/context/DECISION_LEDGER.md](docs/context/DECISION_LEDGER.md) — compact history of *why* decisions were made.
3. [docs/context/PITFALLS_LEDGER.md](docs/context/PITFALLS_LEDGER.md) — solved bugs so agents never repeat past mistakes.
4. For small/local models or barebones harnesses: run `cargo factory context --task "<goal>" --budget 4000`, consult `.agent/cards/*.md`, and verify with `./scripts/policy-proxy.sh && cargo factory verify --json`.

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
  router with `app_http::observe_router`, expose `/metrics`, export OTLP traces to Tempo via
  `app_telemetry::init`, and register a scrape target in `infra/observability/prometheus/prometheus.yml`.
- **Docker & Secret Standards:** Multi-stage non-root images, explicit `HEALTHCHECK`, `internal: true`
  network, zero committed secrets, `SecretString` redaction, and OpenBao KVv2 for runtime secrets.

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
3. Run `./scripts/check-all.sh` (or `make check` inside the tools container).
4. Update required docs/ADR/RFC/SPEC/CHANGELOG if contracts or architecture changed.
5. Do not commit or push without explicit approval from the user or active workflow profile.
