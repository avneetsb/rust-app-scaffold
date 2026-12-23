# Configuration

Configuration is managed exclusively by `crates/app-config` using `figment` with strict startup validation:

1. Built-in safe defaults
2. Optional TOML config file
3. Environment variables (see [../.env.example](../.env.example))
4. Runtime secrets hydrated from OpenBao via `crates/app-secrets`

Critical invariants validated at boot:
- `db_pool_max_connections >= db_pool_min_connections > 0`
- `redis_pool_max_size > 0`, `nats_pool_size > 0`
- `app_log_buffer_lines > 0`, `async_pool_max_concurrency > 0`
- `write_pool_channel_capacity > 0`, `write_pool_batch_size > 0`
- `APP_ENV=production` rejects the default development `OPENBAO_TOKEN`
