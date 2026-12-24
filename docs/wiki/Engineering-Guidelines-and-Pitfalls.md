# Engineering Guidelines & Pitfall Enforcement

Every recurring pitfall across caching, pooling, coding standards, architecture, databases, config drift, patterns, refactoring, testing, and performance is guarded by **automated checks**.

## Guardrail Pipeline

```mermaid
flowchart LR
  Edit["Code / Config Edit"] --> Hook[".githooks/pre-commit"]
  Hook --> Fresh["check-docs-freshness.sh"]
  Hook --> Docs["check-docs.sh (Links + Mermaid)"]
  Edit --> Check["make check"]
  Check --> Arch["check-architecture.sh + arch-tests"]
  Check --> Lint["Clippy (-D warnings) + cargo-deny"]
  Check --> Tests["cargo test --workspace"]
```

## The 10 Enforced Guideline Areas

| Area | Key Rule | Automated Enforcement |
|------|----------|-----------------------|
| **Caching** | `get_or_load_json`, TTL > 0, ±10% jitter, 1 MiB cap, `cache_ops_total`, no `KEYS`/`FLUSHALL` | `crates/app-cache`, `arch-tests::no_dangerous_redis_commands` |
| **Connection Pooling** | Sole constructor in `app-pools`, DB max ≤ 64 (`16` default), retries, `no_proxy`, timeouts > 0 | `scripts/check-architecture.sh`, `AppConfig::validate()` |
| **Coding Practices** | No `unwrap`/`expect`/`panic`/`todo`/`unimplemented`/`await_holding_lock`/`exit`/`std::env::var` | `Cargo.toml` lints, `arch-tests::no_raw_env_var_outside_config` |
| **Architecture** | Acyclic DAG, `observe_router`, `require_auth`, `shutdown_signal`, `publish = false` | `crates/arch-tests` |
| **Database & Schema** | Registered reversible migrations, no `execute_unprepared` outside `app-migrations`, SeaORM transactions | `arch-tests::all_migrations_registered_and_reversible` |
| **Config Drift** | `AppConfig` ↔ `.env.example` ↔ `compose.yaml` ↔ `.env` | `arch-tests`, `cargo factory env-sync --check` |
| **Design Patterns** | Hexagonal ports + fakes, Repository, Registry, `SecretString`, `RateLimiter`/`CircuitBreaker` | `crates/*` architecture |
| **Refactoring** | CodeGraph impact check, `cargo factory snapshot`/`undo`, blast-radius guard | `scripts/policy-proxy.sh` |
| **Testing** | Unit tests in every `app-*` lib crate, TTL-enforcing fakes, live 7-step E2E | `arch-tests::all_library_crates_contain_unit_tests` |
| **Performance** | Criterion benchmarks, release LTO/strip, bounded pools & buffers | `cargo check --workspace --benches`, `Cargo.toml` |

Full details and Mermaid diagrams live in [docs/ENGINEERING_GUIDELINES.md](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/ENGINEERING_GUIDELINES.md).
