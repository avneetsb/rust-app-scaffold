# Living Project Context (Single-Read Agent Orientation)

> Read this file + [DECISION_LEDGER.md](DECISION_LEDGER.md) at session start before exploring files.
> Refresh the auto-generated structural snapshot anytime with `./scripts/refresh-context.sh`.

## Workspace Crates (`crates/*`)
| Crate | Responsibility | Key Exports / Ports |
|-------|---------------|---------------------|
| `app-core` | Zero-I/O domain primitives | `AppError`, `AppResult`, `SecretString`, `RequestContext`, `PageRequest`, `HealthCheck` |
| `app-config` | Validated layered config | `AppConfig` (defaults → TOML → env → OpenBao) |
| `app-telemetry` | Async logs + OTel tracing + metrics | `init`, `LogPoolGuard`, OTLP exporter to Tempo |
| `app-pools` | **Sole pool constructor** | `DbPool`, `RedisPool`, `HttpClientPool`, `QueuePool`, `AsyncTaskPool`, `WritePool<T>` |
| `app-secrets` | OpenBao KVv2 secrets | `SecretProvider`, `OpenBaoClient`, `InMemorySecretProvider` |
| `app-db` | SeaORM entities & export helpers | `ItemRepository`, `TelemetryRow`, `format_vector_literal`, `ExportTable` |
| `app-migrations` | Governed schema migrations | `m0001_items` .. `m0005_jobs_tables` |
| `app-cache` | Pooled Valkey/Redis cache | `CacheStore`, `PooledRedisCache`, `InMemoryCache`, `get_json`/`set_json` |
| `app-events` | NATS JetStream event bus | `EventPublisher`, `JetStreamPublisher`, `EventEnvelope`, `RecordingPublisher` |
| `app-http` | Shared HTTP + auto observability | `ApiError`, `ErrorBody`, `observe_router`, `render_metrics` |
| `app-ml` | Pure-Rust ML flows | `Embedder`, `ModelRegistry`, `cosine_similarity`, optional `burn` feature |
| `app-jobs` | Background & cron job engine | `JobStore`, `JobHandler`, `JobEngine`, `SeaOrmJobStore`, `InMemoryJobStore` |
| `app-auth` | Single-owner auth (0 containers) | `AuthProvider`, `SingleOwnerAuth`, `AuthPrincipal`, `require_auth` middleware |
| `app-storage` | Local-volume blob storage | `BlobStore`, `LocalFsBlobStore`, `InMemoryBlobStore` (S3 swap-ready) |
| `app-notify` | Personal notifications | `Notifier`, `NtfyNotifier`, `WebhookNotifier` (HMAC), `RecordingNotifier` |
| `app-resilience` | Rate limit, breaker, idempotency | `RateLimiter`, `CircuitBreaker`, `check_or_store_idempotency` |
| `xtask` (`factory`) | Deterministic Software Factory CLI | `verify`, `context`, `snapshot`, `undo`, `doctor`, `openapi-export`, `codegen-ts`, `scaffold-*` |
| `arch-tests` | Executable hexagonal DAG tests | `cargo metadata` + SQL/observability/purity fitness checks |
| `app-testkit` | Shared test fixtures/fakes | `test_config`, `test_ml_registry`, re-exported fakes |

## Microservices (`services/*`)
- `api-gateway` (`:3000`) — Items CRUD, `/api/v1/meta`, `/healthz`, `/readyz`, `/metrics`, `/openapi.json`
- `event-worker` (`:9092`) — NATS JetStream consumer + batched `WritePool<TelemetryRow>`
- `ml-service` (`:3001`) — `/api/v1/models`, `/api/v1/embed`, `/api/v1/similarity`, `/openapi.json`
- `migrator` — One-shot SeaORM migration runner
- `scaffold-demo` (`:3002`, **throwaway**) — Full E2E runner, background/cron job demo, demo alert toggle; remove via `./scripts/remove-demo.sh`
- `ui` (`:8080`) — React 19 + Vite + Tailwind v4 + `shadcn/ui` + `allshadcn.com`

## Infrastructure Containers
`ingress` (Caddy 2) · `egress` (Envoy 1.40) · `db` (PostgreSQL 17 + `pgvector`) · `redis` (Valkey 8) · `nats` (JetStream 2.15) · `openbao` (MPL-2.0) · `prometheus` · `alertmanager` · `tempo` · `grafana`
