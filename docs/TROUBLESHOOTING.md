# Troubleshooting

- **Docker daemon unavailable:** Start Docker Desktop / Colima / Docker Engine before running `make up` or `make check`.
- **Service stuck waiting on `migrator`:** Inspect `docker compose logs migrator db`.
- **OpenBao unhealthy:** Check `docker compose logs openbao`; ensure `IPC_LOCK` capability is permitted by your container runtime.
- **Outbound HTTP fails:** Confirm `EGRESS_PROXY_URL=http://egress:3128` is set and the target domain is permitted in `infra/egress/envoy.yaml`.
- **Architecture check fails:** Replace any raw DB/Redis/HTTP/NATS client call with `crates/app-pools`.
- **CodeGraph stale lock:** Run `codegraph unlock .` inside the tools container.
