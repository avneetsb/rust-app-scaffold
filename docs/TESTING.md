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

- **Unit tests:** Co-located in `crates/*` using in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `NoopNotifier`).
- **Architecture & Sync tests (`crates/arch-tests`):** Enforces crate layering rules and guarantees `.env.example` covers every field of `AppConfig`.
- **Policy gates (`scripts/check-*.sh`):** Enforces connection pooling, `observe_router`, non-empty structured Markdown, valid relative links, balanced code fences, and detailed Mermaid diagrams.
- **Contract tests:** `cargo factory openapi-export` + CI `git diff --exit-code contracts/openapi/`.
- **E2E verification:** `POST /demo/api/v1/demo/run-e2e` exercises OpenBao, PostgreSQL OLTP, time-series, Valkey cache, NATS JetStream, `app-ml`, and `LocalFsBlobStore` (`blobs_data`).
- **Agent Evals (`evals/`):** Evaluates harness prompts and solo factory workflows.
