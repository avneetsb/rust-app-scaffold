# Troubleshooting

## Common Issues & Fixes

- **Docker daemon unavailable:** Start Docker Desktop / Colima / Docker Engine before running `make up` or `make check`.
- **`.env` missing keys from `.env.example`:** Run `make env-sync` (or `cargo factory env-sync`). It appends only missing keys and never overwrites existing values.
- **`401 Unauthorized` on `/api/*`:** `app-auth` is enforced in all environments. Sign in via `POST /api/v1/auth/login` or pass `Authorization: Bearer <OWNER_API_KEY>`.
- **`429/503` on login:** `RateLimiter` allows 10 login attempts/minute per username; wait 60s for the window to reset.
- **Grafana / Prometheus / Alertmanager not running:** They are opt-in via `--profile obs`. Run `make up-obs`.
- **Service stuck waiting on `migrator`:** Inspect `docker compose logs migrator db`.
- **OpenBao unhealthy:** Check `docker compose logs openbao`; modern OpenBao dropped `mlock`, so `disable_mlock` must not be set in `infra/openbao/config.hcl`.
- **Envoy egress `healthcheck` fails:** Envoy lacks `curl`/`wget`; keep the Bash `/dev/tcp/127.0.0.1/9901` healthcheck in `compose.yaml`.
- **Internal HTTP calls hit Envoy proxy:** Ensure the target service hostname is listed in `NoProxy` inside `crates/app-pools/src/lib.rs`.
- **Container restart hangs 10s:** Verify the binary uses `app_http::shutdown_signal(&service_name)` to handle `SIGTERM`.
- **OpenAPI drift CI failure:** Run `make contracts` and commit updated `contracts/openapi/*.json` and `ui/src/generated/*.d.ts`.
- **CodeGraph stale lock:** Run `codegraph unlock .` inside the tools container.
- **Known solved failures:** Always check [PITFALLS_LEDGER.md](context/PITFALLS_LEDGER.md) before deep debugging.
