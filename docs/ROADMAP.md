# Roadmap

Tracking completed milestones and upcoming capabilities for the Solo Autonomous Software Factory.

## Completed (Through `v1.0.0`)

- [x] Pure-Rust monorepo, enforced connection pooling (`app-pools`), microservices, Docker ingress/egress, multi-agent lifecycle.
- [x] Dynamic naming (`PROJECT_NAME` + `<SERVICE>_NAME` + `init-project.sh`), UI Console (`shadcn/ui` + AllShadcn), dark-mode default, throwaway `Scaffold Demo`.
- [x] Opt-in observability stack (`--profile obs`): Prometheus, Alertmanager -> `api-gateway` -> `app-notify`, Grafana OSS, Tempo OTLP, `observe_router`.
- [x] Durable background & scheduled jobs (`app-jobs`) with `FOR UPDATE SKIP LOCKED`, stale-lock recovery, partition pruning, and daily trash purge.
- [x] Phase 0: Critical audit bugfixes, Argon2id/CSRF auth, Envoy HTTPS `CONNECT`, Caddy `forward_auth`, `BurnLinearEmbedder`, `pgvector`, dynamic `snapshot`/`undo`.
- [x] Phase 1: Declarative full-stack `FeatureSpec` compiler (`specs/schema.json`, `FACTORY_ANCHOR`, `generate`, `scaffold-*`).
- [x] Phase 2: Small-model cognitive engine (`syn` AST Context, error fingerprinting, worktree `tx`, MCP server, `agent-loop.sh`, exemplars, evals).
- [x] Phase 3: Opt-in `factory-control` sidecar (`--profile studio`), Blueprint Gallery, live preview/apply, Time Machine, self-heal UI.
- [x] Phase 4: Production overlays (`compose.prod.yaml`, `--profile tailnet` & `--profile public`), `app-llm`, encrypted `rclone` backups, `restore-drill.sh`, `deploy-solo.sh`.
- [x] Phase 5: `proptest` suites, ephemeral `compose.test.yaml`, Criterion benchmarks, `load-smoke.sh`, A11y `visual-qa.sh`, CI `remove-demo` smoke check.
- [x] Phase 6: Migration safety analyzer, `app-io` (CSV/JSON/NDJSON), `app-audit` + `m0006` trash bin, `app-webhooks`, PWA offline shell, `new-app-instance.sh`.
- [x] Phase A: Cache metric fix, `WritePool::submit_or_return`, retention/trash jobs, export pagination, `WEBHOOK_SIGNING_SECRET`, OpenBao hydration, `Rust 1.100.1` toolchain pin sync.
- [x] Phase B: BuildKit caching, OCI labels, `CI Gate`, Trivy SARIF, multi-arch GHCR publishing (8 images, SBOM, SLSA, Cosign), `ghcr-cleanup.yml`, `compose.ghcr.yaml`, `cut-release.sh`.
- [x] Phase C: Strict zero-bypass GitHub Rulesets (`main-strict-pr-only` + `immutable-release-tags`), `.githooks/pre-commit` + `.githooks/pre-push`, hardened `policy-proxy.sh`, PR-native `tx pr/sync/gc`, `pr-hygiene.yml`.
- [x] Phase D: Software Factory v3 (AST Context v3, Verifier v3, 14-tool MCP, `agent-loop.sh` v2, AI Spec Drafter, UI Audit/Trash/Export, `justfile` parity, 22 evals, 30 `arch-tests`, Node 24 GH Actions bumps).
- [x] Phase E: Complete docs, `AGENTS.md` + 5 mirrors, `.harnesses/*`, and full GitHub Wiki refresh (10 wiki pages synced via `wiki-sync.yml`).
- [x] Phase F: Tightened `.github/dependabot.yml`, applied safe patch bumps (`deadpool-redis`, `sha2`), upgraded `release.yml` to native multi-arch (`ubuntu-latest` + `ubuntu-24.04-arm`) split-build/merge with dual semver tags (`1.0.0` + `v1.0.0`), and prepared immutable `v1.0.0` release.

## Upcoming (Post-`v1.0.0`)

- [ ] Optional `pg_duckdb` container image profile for in-DB columnar OLAP and direct Parquet export.
- [ ] OpenBao AppRole automated auth + dynamic database credential lease rotation.
- [ ] Full Burn tensor training & inference pipeline example (`app-ml --features burn`).
- [ ] Optional S3/RustFS adapter implementing `app_storage::BlobStore` for multi-host deployments.
- [ ] Scheduled automated off-machine encrypted backup sync job powered by `app-jobs`.
