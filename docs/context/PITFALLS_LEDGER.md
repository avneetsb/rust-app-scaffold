# Episodic Pitfalls Ledger (Small-Model Failure Memory)

## Recorded Pitfalls

> Read before debugging or editing. Add new solved failures via:
> `cargo factory pitfall --symptom "..." --cause "..." --fix "..."`

| Date | Symptom | Root Cause | Permanent Fix / Rule |
|------|---------|------------|----------------------|
| 2026-12-23 | `cargo deny` fails with `wildcard` on internal workspace crates | Private monorepo path deps need `publish = false` for `allow-wildcard-paths = true` | Always include `publish = false` in every `crates/*/Cargo.toml` and `services/*/Cargo.toml`. |
| 2026-12-23 | Rust 2024 `E0515` returning `impl IntoResponse` borrowing `&PrometheusHandle` | Rust 2024 RPIT captures all in-scope lifetimes by default | Add `+ use<>` to `impl IntoResponse + use<>` when returning owned response types. |
| 2026-12-24 | OpenBao container crash-loops on startup | Modern OpenBao dropped `mlock`; `disable_mlock = false` is rejected | Never set `disable_mlock` in `infra/openbao/config.hcl`; mount prod config outside `/openbao/config` in `-dev` mode. |
| 2026-12-24 | PostgreSQL `\COPY public.telemetry_events TO ...` fails | Partitioned tables cannot be copied directly by table name | Always use `\COPY (SELECT * FROM public.<table>) TO ... WITH CSV HEADER`. |
| 2026-12-24 | Grafana Tempo 3.x fails to parse `tempo.yaml` | Top-level `ingester:` and `compactor:` removed in Tempo 3 config schema | Keep `infra/observability/tempo/tempo.yaml` minimal (`server`, `distributor`, `storage`). |
| 2026-12-24 | Clippy / tracing bug holding `span.enter()` across `.await` | Entered span guard is `!Send` and leaks across tasks | Always attach spans to futures with `tracing::Instrument::instrument(fut, span)`. |
| 2026-12-24 | `.env` drifts behind `.env.example` after new phases | Bootstrap only copied `.env.example` when `.env` was missing | Run `cargo factory env-sync` (non-destructive append) via `bootstrap.sh`/`init-project.sh`/`make env-sync`; verified by `arch-tests`. |
| 2026-12-24 | `envoyproxy/envoy:v1.40.0` healthcheck fails with `curl`/`wget` or HTTP/1.0 `426 Upgrade Required` | Envoy minimal image lacks `curl`/`wget` and admin rejects HTTP/1.0 | Use Bash `/dev/tcp/127.0.0.1/9901` with `GET /ready HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n`. |
| 2026-12-24 | Internal service calls routed through Envoy egress proxy when `HTTP_PROXY` is set | `reqwest` honors `HTTP_PROXY` unless `no_proxy` is configured | Always set `.no_proxy(...)` for internal Compose DNS names inside `HttpClientPool::build`. |
| 2026-12-24 | `docker compose restart` hangs 10s then SIGKILLs Rust service | Service only listened for `SIGINT` (`ctrl_c`), ignoring `SIGTERM` | Always pass `app_http::shutdown_signal(&service_name)` to Axum and `event-worker`. |
| 2026-12-25 | `cargo-deny` CI fails while local check passes | CI action checks all features (`burn-tensor` -> `colored` `MPL-2.0`) while `deny.toml` had `all-features = false` | Set `[graph] all-features = true` and allow OSI-approved `MPL-2.0` in `deny.toml`. |
| 2026-12-25 | Cache stampede / unbounded cache keys / silent stale memory fakes | Missing TTL validation, jitter, payload cap, and TTL eviction in `InMemoryCache` | Use `app_cache::get_or_load_json`, `validate_cache_write` (`ttl > 0`, `<= 1 MiB`), `jittered_ttl`, and TTL-aware `InMemoryCache`. |
| 2026-12-25 | Single-machine PostgreSQL connection exhaustion risk | Default `DB_POOL_MAX_CONNECTIONS=24` across 4 DB services approaches `max_connections=100` | Default `DB_POOL_MAX_CONNECTIONS=16` and reject `> 64` or zero timeouts in `AppConfig::validate()`. |
| 2026-12-25 | `shellcheck` warns `SC1107` on `.shellcheckrc` | `severity=warning` is a CLI flag, not a valid `.shellcheckrc` directive | Remove `severity=` from `.shellcheckrc` and pass `--severity=warning` in CI/CLI. |
| 2026-12-25 | `app-jobs` overwrites mid-run cancellation back to `succeeded`/`pending` | `run_job` reused stale `job.cancel_requested` snapshot from `claim_due` | Always re-read `cancel_requested` with `SELECT ... FOR UPDATE` inside `tx` in `mark_completed`/`mark_failed`. |
| 2026-12-25 | `event-worker` ACKs NATS JetStream messages before DB batch commits | `msg.ack()` ran right after `writer.submit()` channel enqueue | Carry `jetstream::Message` inside `WritePool<PendingEvent>` and ACK only after DB commit (NAK on failure). |
| 2026-12-25 | Envoy egress proxy breaks outbound HTTPS calls | Missing HTTP `CONNECT` upgrade config & `connect_matcher` route | Enable `upgrade_configs: [{ upgrade_type: CONNECT }]` + explicit domain allowlist (`host` + `host:443`). |
| 2026-12-25 | `app-ml` property test `hash_embedder_always_unit_norm_and_finite` fails on random seed with `norm = 0.0` | Signed-hashing buckets (`+1` / `-1`) can cancel to exact zero vector on small dimensions | Allow `norm == 0.0 || (norm - 1.0).abs() < 1e-4` when verifying `HashEmbedder` unit normalization and guard `self_sim` on `norm > 0.0`. |
| 2026-12-25 | `cache_ops_total` double-counted 2x in Prometheus dashboards | Both `get_or_load_json` and `PooledRedisCache::get_raw` incremented `cache_ops_total{op="get"}` | Record `cache_ops_total` solely inside `CacheStore` adapters (`PooledRedisCache`). |
| 2026-12-25 | Every `tools` container run re-downloads 5 Rust toolchain components (~25s overhead) | `rust-toolchain.toml` used `channel = "stable"` while Dockerfiles pinned `rust:1.95-*` | Pin `rust-toolchain.toml` (`1.100.0`) and Dockerfiles (`rust:1.100-*`) together; enforced by `arch-tests::docker_and_toolchain_versions_match`. |
