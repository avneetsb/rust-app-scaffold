# Testing & Verification Strategy

Run all tests inside the containerized toolchain (zero host dependency) using `make check` or `make test`.

## Verification Pyramid

```mermaid
flowchart BT
  Unit["1. Unit & Fake Tests (crates/* + app-testkit + InMemory*)"]
  Arch["2. Architecture & Sync Tests (crates/arch-tests + env_example_covers_all_app_config_fields)"]
  Policy["3. Static Policy Gates (check-architecture, check-docs + Mermaid, check-lifecycle, clippy, deny)"]
  Contracts["4. Contract Drift & UI Gates (openapi-export, codegen-ts, npm typecheck/lint/build)"]
  E2E["5. Live Container E2E (/api/v1/auth/login, /demo/api/v1/demo/run-e2e, SIGTERM, backup/restore)"]
  Unit --> Arch
  Arch --> Policy
  Policy --> Contracts
  Contracts --> E2E
```

## Commands

```bash
make test                                  # Workspace unit tests
make check                                 # Arch, docs, Mermaid, lifecycle, fmt, clippy, deny, tests
cargo factory verify --json                # Machine-readable gate output for coding agents
cargo factory env-sync --check             # Verify .env covers all .env.example keys
cargo factory doctor                       # Inspect Docker, containers, .env sync, contracts
make visual-qa                             # Optional headless UI screenshot verification
make bench                                 # Criterion benchmarks (crates/app-ml)
```

## Testing Layers

- **Unit tests:** Co-located in every `crates/app-*` library crate (enforced by `arch-tests::all_library_crates_contain_unit_tests`) using TTL-enforcing in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `RecordingNotifier`).
- **Architecture & Sync tests (`crates/arch-tests`):** Enforces crate DAG purity, service wiring (`observe_router`, `require_auth`, `shutdown_signal`, `app_telemetry::init`), SQL safety, no raw `std::env::var`, no dangerous Redis commands, `publish = false`, registered reversible migrations, `AppConfig` & `compose.yaml` coverage in `.env.example`, and no raw UI `fetch()`.
- **Policy gates (`scripts/check-*.sh`):** Enforces connection pooling, non-empty structured Markdown, valid relative links, balanced code fences, detailed Mermaid diagrams, and docs freshness (`scripts/check-docs-freshness.sh`).
- **Benchmarks & E2E:** `cargo check --workspace --benches`, `POST /demo/api/v1/demo/run-e2e` (7 live steps incl. `local-blob-storage`), and `evals/`.
