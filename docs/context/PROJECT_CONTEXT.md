# Living Project Context (Single-Read Agent Orientation)

> Read this file + [DECISION_LEDGER.md](DECISION_LEDGER.md) + [PITFALLS_LEDGER.md](PITFALLS_LEDGER.md) at session start before exploring files.
> Refresh the auto-generated structural snapshot anytime with `make refresh-context` (`./scripts/refresh-context.sh`).

## Workspace Crates (`crates/*`)

| Crate | Responsibility | Key Exports / Ports |
|-------|---------------|---------------------|
| `app-core` | Zero-I/O domain primitives | `AppError`, `AppResult`, `SecretString`, `RequestContext`, `PageRequest`, `HealthCheck` |
| `app-config` | Validated layered config | `AppConfig` (defaults -> TOML -> `.env` -> OpenBao; prod rejects all 5 default dev secrets) |
| `app-telemetry` | Async logs + OTel tracing + metrics | `init`, `LogPoolGuard`, opt-in OTLP exporter to Tempo |
| `app-pools` | **Sole pool constructor** | `DbPool` (startup retry), `RedisPool`, `HttpClientPool` (`no_proxy`), `QueuePool` (startup retry), `AsyncTaskPool`, `WritePool<T>` |
| `app-secrets` | OpenBao KVv2 secrets | `SecretProvider`, `OpenBaoClient`, `InMemorySecretProvider` |
| `app-db` | SeaORM entities & transactional export helpers | `ItemRepository`, `TelemetryRow`, `insert_telemetry_batch` (tx), `format_vector_literal`, `ExportTable` |
| `app-migrations` | Governed schema migrations | `m0001_items` .. `m0006_create_audit_logs` |
| `app-cache` | Pooled Valkey/Redis cache | `CacheStore`, `PooledRedisCache`, `InMemoryCache` (TTL), `get_or_load_json`, `jittered_ttl`, `cache_ops_total` |
| `app-events` | NATS JetStream event bus | `EventPublisher`, `JetStreamPublisher`, `EventEnvelope`, `subjects::dead_letter`, `RecordingPublisher` |
| `app-http` | Shared HTTP + auto observability + shutdown | `ApiError`, `ErrorBody`, `observe_router` (body limit + security headers), `shutdown_signal` (`SIGINT`+`SIGTERM`), `render_metrics` |
| `app-ml` | Pure-Rust ML flows | `Embedder`, `ModelRegistry`, `cosine_similarity`, optional `burn` feature |
| `app-jobs` | Background & cron job engine | `JobStore` (`recover_stale_running`), `JobHandler`, `JobEngine`, `SeaOrmJobStore`, `InMemoryJobStore` |
| `app-auth` | Single-owner auth (0 containers) | `AuthProvider`, `SingleOwnerAuth`, `AuthPrincipal`, `require_auth` (enforced on all `/api/*`) |
| `app-storage` | Local-volume blob storage | `BlobStore`, `LocalFsBlobStore` (`blobs_data`), `InMemoryBlobStore` (S3 swap-ready) |
| `app-notify` | Personal notifications | `Notifier`, `NtfyNotifier`, `WebhookNotifier` (HMAC), `RecordingNotifier`, `build_notifier` |
| `app-llm` | Hexagonal LLM port | `LlmClient`, `OllamaLlmClient`, `OpenAiCompatibleLlmClient`, `AnthropicLlmClient`, `ResilientLlmClient`, `InMemoryLlmClient`, `build_llm_client` |
| `app-io` | Portable tabular import/export | `TabularFormat`, `encode_csv`, `decode_csv`, `export_records`, `import_records`, `infer_tabular_schema` |
| `app-audit` | Immutable audit & trash bin | `AuditStore`, `SeaOrmAuditStore`, `InMemoryAuditStore`, `AuditEntry`, `TrashRecord` |
| `app-webhooks` | Signed webhook connectors | `sign_webhook_payload`, `verify_webhook_signature`, `WebhookDispatcher`, `PooledWebhookDispatcher`, `RecordingWebhookDispatcher` |
| `app-resilience` | Rate limit, breaker, idempotency | `RateLimiter` (login 10/min), `CircuitBreaker`, `check_or_store_idempotency` |
| `xtask` (`factory`) | Deterministic Software Factory CLI & lib | `anchors`, `compiler`, `spec` lib exports + `verify`, `context`, `tx`, `mcp`, `check-migrations`, `env-sync`, `snapshot`, `undo`, `doctor`, `openapi-export`, `codegen-ts`, `validate-spec`, `generate`, `scaffold-*` |
| `arch-tests` | Executable fitness tests | Hexagonal DAG + SQL/observability/purity + `env_example_covers_all_app_config_fields` |
| `app-testkit` | Shared test fixtures/fakes | `test_config`, `test_ml_registry`, re-exported fakes |

## Microservices (`services/*`)

- `api-gateway` (`:3000`) — Auth login/logout/me (rate-limited, `X-API-Key` + `Authorization: ApiKey`), Items CRUD (audited + soft-delete trash bin), `/api/v1/items/export` (CSV/JSON/NDJSON), `/api/v1/audit`, `/api/v1/trash`, `/api/v1/webhooks/verify`, Jobs, Blobs, `/api/v1/alerts/webhook` (Alertmanager -> `app-notify`), `/api/v1/meta` (incl. `scaffold_demo`), `/healthz`, `/readyz`, `/metrics`, `/openapi.json`
- `event-worker` (`:9092`) — NATS JetStream consumer + DLQ routing (`event_worker_dlq_total`) + batched `WritePool<TelemetryRow>`
- `ml-service` (`:3001`) — Authenticated `/api/v1/models`, `/api/v1/embed`, `/api/v1/similarity`, `/openapi.json`
- `migrator` — One-shot SeaORM migration runner
- `scaffold-demo` (`:3002`, **throwaway**) — 7-step E2E runner (incl. `local-blob-storage`), background/cron job demo (graceful scheduler shutdown), demo alert toggle; remove via `./scripts/remove-demo.sh --apply`
- `factory-control` (`:3099`, opt-in `--profile studio`) — Localhost-only interactive Factory Studio control plane (disabled in production): Blueprint Gallery, spec preview/apply, Time Machine scanner, plain-English incidents, self-heal actions, redacted integrations status
- `ui` (`:8080`) — React 19 + Vite + Tailwind v4 + `shadcn/ui` + `allshadcn.com` + Owner Sign-In + Factory Studio + typed API client (`ui/src/generated/*.d.ts`)
<!-- FACTORY_ANCHOR:context_services -->

## Infrastructure Containers

- **Lean default:** `ingress` (Caddy 2) · `egress` (Envoy 1.40) · `db` (PostgreSQL 17 + `pgvector`) · `redis` (Valkey 8) · `nats` (JetStream 2.15) · `openbao` (MPL-2.0)
- **Opt-in `--profile obs` (`make up-obs`):** `prometheus` · `alertmanager` · `tempo` · `grafana`
- **Opt-in `--profile llm` (`make up-llm`):** `ollama` (`compose.llm.yaml`)
- **Opt-in `--profile studio` (`make up-studio`):** `factory-control` (`compose.studio.yaml`, `127.0.0.1:3099`, disabled in production)
- **Production overlay (`compose.prod.yaml`):** resource limits, `read_only`, `APP_ENV=production`, opt-in `--profile tailnet` (`tailscale`) & `--profile public` (`ingress-public` + `Caddyfile.prod`)
- **Tooling `--profile tools`:** `tools` (`compose.tools.yaml`)

All long-running services include explicit `HEALTHCHECK`, log rotation (`json-file 10m × 3`), and Rust services enforce `cap_drop: [ALL]`, `no-new-privileges:true`, `stop_grace_period: 30s`, and `blobs_data` mount where needed.
