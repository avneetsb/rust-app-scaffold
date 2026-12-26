# Testing & Verification Strategy

Run all tests inside the containerized toolchain (zero host dependency) using `make check` or `make test`.

## Verification Pyramid

```mermaid
flowchart BT
  Unit["1. Unit, Fake & Router Tests (23 crates + 4 services + Vitest UI)"]
  Props["2. Property Tests (7 proptest suites: core, ml, storage, resilience, io, webhooks, auth)"]
  Arch["3. Architecture & Sync Tests (crates/arch-tests: 31 syn AST fitness functions)"]
  Policy["4. Static Policy Gates (check-architecture, check-docs, syn check-migrations, clippy, deny)"]
  Int["5. Ephemeral Container Integration (compose.test.yaml: PG+pgvector, Valkey, NATS)"]
  Contracts["6. Contract Drift, Remove-Demo Smoke & UI Gates (openapi, codegen-ts, vitest, vite)"]
  Perf["7. Visual QA + A11y (Playwright), Criterion Benches, Load Smoke & 22 Behavioral Evals"]
  Unit --> Props --> Arch --> Policy --> Int --> Contracts --> Perf
```

## Commands

```bash
make test                                  # Workspace unit, router, exemplar & 7 property test suites
make ui-check                              # UI typecheck, ESLint, Vitest unit tests & Vite build
make test-integration                      # Ephemeral tmpfs PG+pgvector, Valkey, NATS integration tests
make check                                 # Arch, docs, Mermaid, lifecycle, fmt, clippy, env-sync, check-migrations, deny, tests
cargo factory verify --json                # Verifier v4: 12 checks + Clippy JSON + cargo-deny + repair hints
cargo factory check-migrations             # Syn AST detector for destructive SQL in migration up() methods
cargo factory doctor                       # Inspect Docker, containers, .env sync, contracts
make visual-qa                             # Authenticated desktop/mobile dark/light + WCAG A11y QA
make load-smoke                            # Containerized HTTP load smoke (p50/p95/p99 + RPS)
make bench                                 # Criterion benchmarks (ml, cache, resilience, auth)
./scripts/restore-drill.sh                 # Ephemeral tmpfs Postgres backup restore verification
```

## Testing Layers

- **Unit & In-Memory Router tests:** Co-located in every `crates/app-*` library crate using TTL-enforcing in-memory fakes (`InMemoryCache`, `RecordingPublisher`, `InMemoryBlobStore`, `InMemoryJobStore`, `RecordingNotifier`, `InMemoryLlmClient`, `InMemoryAuditStore`, `RecordingWebhookDispatcher`) **plus** offline `tower::ServiceExt::oneshot` HTTP router test suites in `api-gateway`, `ml-service`, `scaffold-demo`, and `factory-control`, `event-worker` partition-safety unit tests, and **Vitest** unit tests in `ui/src/lib/api.test.ts`.
- **Property tests (`proptest` — 7 suites):** `tests/props.rs` suites across `app-core`, `app-ml`, `app-storage`, `app-resilience`, `app-io` (CSV round-trip + formula neutralization + JSON/NDJSON), `app-webhooks` (HMAC + byte-flip + extreme timestamps), and `app-auth` (session tokens + tamper + version bump).
- **Architecture & Governance tests (`crates/arch-tests` — 31 tests):** Enforces hexagonal DAG purity, auto-discovered HTTP services (`observe_router`, `require_auth`, `shutdown_signal`, `app_telemetry::init`, `--dump-openapi`), `syn` AST SQL-taint / `env::var` / `utoipa::path` checks, recursive UI `fetch(` ban, `publish = false`, registered reversible migrations (`m0001..m0006`), `AppConfig` & `compose.prod.yaml` coverage (incl. OpenBao Raft+TLS), PWA v2 service worker bypassing `/api/*`, `factory-control` refusing production, Rust toolchain ↔ Dockerfile version match, GitHub rulesets (incl. `code_scanning` CodeQL + blocking Trivy `exit-code: "1"`), `justfile`/`Makefile` parity, 20-tool MCP coverage, 9-image GHCR `DEMO` markers, and `>= 20` behavioral eval tasks.
- **Verifier v4 (`cargo factory verify --json`):** Runs 12 checks (`arch`, `docs`, `docs_fresh`, `lifecycle`, `env_sync`, `migrations`, `fmt`, `clippy` JSON, `test`, `benches`, `deny`, read-only `openapi_drift`) with error-code-preserving FNV-1a fingerprinting and targeted repair hints.
- **Evals (`evals/tasks.json`):** 22 behavioral benchmark tasks (`assert_cmd` + `must_change`; no-op `true` scores `0%`) with automatic `CARGO_TARGET_DIR` reuse in `evals/run-eval.sh`.
- **Ephemeral Integration & E2E:** `compose.test.yaml` verifies real `m0001..m0006` `up -> down -> up` migration reversibility and mid-run job cancellation; `POST /demo/api/v1/demo/run-e2e` runs 7 live end-to-end checks.
