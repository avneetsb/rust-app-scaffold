# Testing & Verification Strategy

Run all tests inside the containerized toolchain (zero host dependency) using `make check` or `make test`.

## Verification Pyramid

```mermaid
flowchart BT
  Unit["1. Unit & Fake Tests (crates/* + app-testkit + exemplars)"]
  Props["2. Property Tests (proptest: app-core, app-ml, app-storage, app-resilience)"]
  Arch["3. Architecture & Sync Tests (crates/arch-tests: 20 fitness functions)"]
  Policy["4. Static Policy Gates (check-architecture, check-docs, check-lifecycle, clippy, deny)"]
  Int["5. Ephemeral Container Integration (compose.test.yaml: PG+pgvector, Valkey, NATS)"]
  Contracts["6. Contract Drift, Remove-Demo Smoke & UI Gates (openapi, codegen-ts, vite)"]
  Perf["7. Visual QA + A11y (Playwright), Criterion Benches & Load Smoke"]
  Unit --> Props --> Arch --> Policy --> Int --> Contracts --> Perf
```

## Commands

```bash
make test                                  # Workspace unit, exemplar & property tests
make test-integration                      # Ephemeral tmpfs PG+pgvector, Valkey, NATS integration tests
make check                                 # Arch, docs, Mermaid, lifecycle, fmt, clippy, deny, tests
cargo factory verify --fast --json         # Machine-readable gate output with repair hints
cargo factory env-sync --check             # Verify .env covers all .env.example keys
cargo factory doctor                       # Inspect Docker, containers, .env sync, contracts
make visual-qa                             # Authenticated desktop/mobile dark/light + A11y QA
make load-smoke                            # Containerized HTTP load smoke (p50/p95/p99 + RPS)
make bench                                 # Criterion benchmarks (ml, cache, resilience, auth)
```

## Testing Layers

- **Unit tests:** Co-located in every `crates/app-*` library crate (enforced by `arch-tests::all_library_crates_contain_unit_tests`) using TTL-enforcing in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `RecordingNotifier`).
- **Architecture & Sync tests (`crates/arch-tests`):** Enforces crate DAG purity, service wiring (`observe_router`, `require_auth`, `shutdown_signal`, `app_telemetry::init`), SQL safety, no raw `std::env::var`, no dangerous Redis commands, `publish = false`, registered reversible migrations, `AppConfig` & `compose.yaml` coverage in `.env.example`, and no raw UI `fetch()`.
- **Policy gates (`scripts/check-*.sh`):** Enforces connection pooling, non-empty structured Markdown, valid relative links, balanced code fences, detailed Mermaid diagrams, and docs freshness (`scripts/check-docs-freshness.sh`).
- **Benchmarks & E2E:** `cargo check --workspace --benches`, `POST /demo/api/v1/demo/run-e2e` (7 live steps incl. `local-blob-storage`), and `evals/`.
