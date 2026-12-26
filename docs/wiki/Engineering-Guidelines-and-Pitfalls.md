# Engineering Guidelines & Pitfalls

Every common failure mode in a growing Rust + Docker monorepo is guarded by executable checks rather than prose alone.

## Guardrail Categories

- **Caching (`crates/app-cache`):** Use `get_or_load_json`, positive bounded TTLs, jitter (`jittered_ttl`), and `<= 1 MiB` payloads. Never call `FLUSHALL` or double-count `cache_ops_total{op="get"}` (metrics live solely inside `CacheStore` adapters).
- **Connection Pooling (`crates/app-pools`):** Single-machine budget `DB_POOL_MAX_CONNECTIONS <= 64` (default `16`). Use `WritePool::submit_or_return` so backpressure cleanly NAKs JetStream messages with retry delay instead of silently dropping data.
- **Database & Migrations (`crates/app-db`, `app-migrations`):** Additive expand-and-contract `up()` migrations (`m0001..m0006`); reversals live in `down()`. Enforced by `syn` AST `cargo factory check-migrations`, `scripts/check-all.sh`, CI, and Verifier v4.
- **Bounded Queries & Exports:** No unbounded `SELECT * FROM` without `WHERE`/`LIMIT`. `GET /api/v1/items/export` paginates `1..=100` rows per page (capped at 10,000 rows) with `X-Exported-Rows`.
- **Config & Toolchain Sync:** Every `AppConfig` field and `compose.prod.yaml` `${VAR}` must exist in `.env.example`. `rust-toolchain.toml` (`1.100.1`), `Dockerfile.rust`, and `Dockerfile.tools` stay pinned together via `arch-tests::docker_and_toolchain_versions_match`.
- **No Raw Clients or Secrets:** No `std::env::var`, raw UI `fetch()`, `unwrap()`/`expect()`/`panic!()` in prod, or fallback from `WEBHOOK_SIGNING_SECRET` to `OWNER_API_KEY`.
- **Parity, Tests & Evals:** All **31 `syn` AST `arch-tests`**, **7 `proptest` suites**, offline HTTP router tests (`api-gateway`, `ml-service`, `scaffold-demo`, `factory-control`), **Vitest UI tests**, `justfile`/`Makefile` parity, 20-tool MCP v2 coverage, 22 behavioral eval tasks, and GitHub Ruleset/hook integrity.
