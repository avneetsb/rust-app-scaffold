# Episodic Pitfalls Ledger (Small-Model Failure Memory)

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
