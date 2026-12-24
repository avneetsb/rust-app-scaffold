# Roadmap

Tracking completed milestones and upcoming capabilities for the Solo Autonomous Software Factory.

## Completed

- [x] Pure-Rust monorepo, enforced connection pooling, microservices, Docker ingress/egress, multi-agent lifecycle.
- [x] Dynamic naming (`PROJECT_NAME` + `<SERVICE>_NAME` + `init-project.sh`), UI Console (`shadcn/ui` + AllShadcn), throwaway `Scaffold Demo`.
- [x] Opt-in observability stack (`--profile obs`): Prometheus, Alertmanager, Grafana OSS, Tempo OTLP distributed tracing, `observe_router`.
- [x] Durable background & scheduled jobs (`crates/app-jobs`) with `FOR UPDATE SKIP LOCKED` and stale-lock recovery.
- [x] Solo Autonomous Software Factory Phases 1–4 (`cargo factory`, `arch-tests`, `app-auth`, `app-storage`, `app-notify`, `app-resilience`, Factory Studio, `--profile llm`, OpenAPI/TS codegen, `backup.sh`/`restore.sh`).
- [x] Resilience, `.env` sync, `SIGTERM` shutdown, JetStream DLQ routing, transactional batches, container hardening, and Mermaid-validated docs.

## Planned

- [ ] Optional `pg_duckdb` container image profile for in-DB columnar OLAP and direct Parquet export.
- [ ] OpenBao AppRole automated auth + dynamic database credential lease rotation.
- [ ] Full Burn tensor training & inference pipeline example (`app-ml --features burn`).
- [ ] Optional S3/RustFS adapter implementing `app_storage::BlobStore` for multi-host deployments.
- [ ] Scheduled automated off-machine encrypted backup sync job powered by `app-jobs`.
