# Testing & Verification Strategy

Run all tests inside the containerized toolchain (zero host dependency) using `make check` or `make test`.

## Verification Pyramid

```mermaid
flowchart BT
  Unit["1. Unit & Fake Tests (23 crates + app-testkit + exemplars)"]
  Props["2. Property Tests (proptest: app-core, app-ml, app-storage, app-resilience)"]
  Arch["3. Architecture & Sync Tests (crates/arch-tests: 30 fitness functions)"]
  Policy["4. Static Policy Gates (check-architecture, check-docs, check-migrations, clippy, deny)"]
  Int["5. Ephemeral Container Integration (compose.test.yaml: PG+pgvector, Valkey, NATS)"]
  Contracts["6. Contract Drift, Remove-Demo Smoke & UI Gates (openapi, codegen-ts, vite)"]
  Perf["7. Visual QA + A11y (Playwright), Criterion Benches, Load Smoke & 22 Evals"]
  Unit --> Props --> Arch --> Policy --> Int --> Contracts --> Perf
```

## Commands

```bash
make test                                  # Workspace unit, exemplar & property tests
make test-integration                      # Ephemeral tmpfs PG+pgvector, Valkey, NATS integration tests
make check                                 # Arch, docs, Mermaid, lifecycle, fmt, clippy, env-sync, check-migrations, deny, tests
cargo factory verify --json                # Verifier v3: 11 checks + deterministic fingerprint + repair hints
cargo factory check-migrations             # Detect destructive SQL in SeaORM migration up() methods
cargo factory doctor                       # Inspect Docker, containers, .env sync, contracts
make visual-qa                             # Authenticated desktop/mobile dark/light + WCAG A11y QA
make load-smoke                            # Containerized HTTP load smoke (p50/p95/p99 + RPS)
make bench                                 # Criterion benchmarks (ml, cache, resilience, auth)
./scripts/restore-drill.sh                 # Ephemeral tmpfs Postgres backup restore verification
```

## Testing Layers

- **Unit tests:** Co-located in every `crates/app-*` library crate using TTL-enforcing in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `RecordingNotifier`, `InMemoryLlmClient`, `InMemoryAuditStore`, `RecordingWebhookDispatcher`).
- **Property tests (`proptest`):** `tests/props.rs` suites across `app-core`, `app-ml`, `app-storage`, and `app-resilience`.
- **Architecture & Governance tests (`crates/arch-tests` — 30 tests):** Enforces hexagonal DAG purity, `observe_router`, `require_auth`, `shutdown_signal`, `app_telemetry::init`, SQL safety, no raw `std::env::var`, no dangerous Redis commands, `publish = false`, registered reversible migrations (`m0001..m0006`), `AppConfig` & `compose.prod.yaml` coverage in `.env.example`, no raw UI `fetch()`, PWA service worker bypassing `/api/*`, `factory-control` refusing production, Rust toolchain ↔ Dockerfile version match, GitHub rulesets & hooks enforcement, `justfile`/`Makefile` parity, 14-tool MCP coverage, and `>= 20` eval tasks.
- **Verifier v3 (`cargo factory verify --json`):** Runs `arch`, `docs`, `docs_fresh`, `lifecycle`, `env_sync`, `migrations`, `fmt`, `clippy`, `test`, `benches`, and `openapi_drift` with deterministic error fingerprinting and targeted repair hints (`DYN_COMPAT`, `TYPE_MISMATCH`, `MIGRATION_DESTRUCTIVE`, `OPENAPI_DRIFT`, `TOO_MANY_LINES`, `RUSTFMT`, `ENV_SYNC`, etc.).
- **Evals (`evals/tasks.json`):** 22 benchmark tasks spanning Tier 1 fast edits, Tier 2 vertical slices (`app-llm`, `app-io`, `app-audit`, `app-webhooks`, `factory-control`), and pitfall traps (`DROP TABLE`, direct `main` commits, cache TTL, raw `fetch()`, SQL interpolation, `.env.example` drift).
- **Ephemeral Integration & E2E:** `compose.test.yaml` verifies real `m0001..m0006` `up -> down -> up` migration reversibility and mid-run job cancellation; `POST /demo/api/v1/demo/run-e2e` runs 7 live end-to-end checks.
