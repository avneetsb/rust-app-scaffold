# Interactive Factory Studio & Self-Healing Control Plane

Phase 3 ships an opt-in, localhost-only control plane (`services/factory-control`, `--profile studio`) that turns the Factory Studio UI into an interactive workbench for non-technical single-owner builders — without mounting `docker.sock` or running in production.

## Architecture Overview

```mermaid
flowchart TD
    UI["Factory Studio UI (ui/src/components/FactoryStudioView.tsx)"] -->|"/studio-api/* (dev Caddy only)"| Caddy["ingress (Caddy :80)"]
    Caddy --> Studio["factory-control (127.0.0.1:3099, --profile studio)"]
    Studio -->|"Refuses APP_ENV=production"| Guard["app-auth require_auth + Prod Guard"]
    Guard --> Compiler["xtask lib (spec + compiler + anchors)"]
    Guard --> Jobs["DbPool / SeaOrmJobStore (recover_stale, cancel)"]
    Guard --> Vault["OpenBaoClient (redacted status)"]
    Guard --> Llm["app-llm (build_llm_client)"]
    Guard --> Notify["app-notify (build_notifier)"]
    Guard --> TimeMachine["Pure-Rust Scanner (.git tags, backups/, .factory-tx/)"]
```

## Starting & Stopping Factory Studio

```bash
# Start alongside lean stack (or add --profile obs for Prometheus/Grafana)
make up-studio

# Stop and remove cleanly when finished
docker compose -f compose.yaml -f compose.studio.yaml stop factory-control
docker compose -f compose.yaml -f compose.studio.yaml rm -f factory-control
```

By default, `FACTORY_ALLOW_WRITE=false` so preview, Blueprint Gallery, Time Machine, Health/Incidents, Self-Heal, and Vault/Integrations status work in safe read-only mode while `POST /api/v1/studio/specs/apply` returns `403 Forbidden`. Set `FACTORY_ALLOW_WRITE=true` in `.env` only when you explicitly want the UI to write generated files to the mounted `/workspace`.

## Security Boundaries

- **Strictly Excluded from Production:** `compose.prod.yaml` and `infra/ingress/Caddyfile.prod` omit `factory-control` and `/studio-api/*`, and `factory-control` aborts startup when `APP_ENV=production`.
- **Localhost-Only & Authenticated:** Bound to `127.0.0.1:${STUDIO_PORT:-3099}:3099` and wrapped in `app_auth::require_auth` (`cookie`, `Bearer`, `X-API-Key`, or `Authorization: ApiKey`).
- **Zero Dangerous Mounts:** Never mounts `/var/run/docker.sock` or host root, and runs with `cap_drop: [ALL]` and `no-new-privileges:true`.
- **No Secret Leakage:** `GET /api/v1/studio/integrations` exposes booleans (`*_configured`) and non-secret endpoints only.

## Blueprint Gallery & Endpoints

Four validated personal-app blueprints live in `specs/examples/`:

- `expense.yaml` — expense tracking with typestate approval workflow & monthly cron rollup
- `note.yaml` — knowledge-base notes with `tsvector` search & `pgvector` embeddings
- `habit.yaml` — habit tracker with streaks & daily reminder job
- `inventory.yaml` — home inventory with warranty dates & replacement value

Endpoints exposed under `/api/v1/studio/*` (OpenAPI 3.1 at `/openapi/studio.json`):

- `GET /status` — control plane status, active LLM/notify channels, and dependency probes
- `GET /doctor` — plain-English workspace & dependency doctor checklist (`.env` key sync count without values, OpenBao, backups, snapshots, active worktrees, write gate)
- `GET /blueprints` — Blueprint Gallery parsed from `specs/examples/*.yaml`
- `POST /specs/draft` — plain-English AI spec drafter (`app-llm` with sanitized deterministic fallback)
- `POST /specs/preview` — validates YAML and returns both raw lines and structured `file_previews` (`CREATE` / `PATCH`) with truncated `content_preview` for existing files
- `POST /specs/apply` — compiles spec into workspace when `FACTORY_ALLOW_WRITE=true` (gated behind a confirmation dialog in the UI)
- `POST /specs/uncompile` — reverses a compiled spec's generated files and anchored blocks when `FACTORY_ALLOW_WRITE=true` (gated behind a confirmation dialog in the UI)
- `GET /timemachine` — lists `factory-snap-*` tags, `backups/` archives, and `.factory-tx/` worktrees
- `GET /health/incidents` — plain-English health, stuck-job (>10m), & failed-job incident report with one-click action hints
- `POST /self-heal` — `recover_stale_jobs`, `retry_job`, `cancel_job`, `test_notification`, `test_llm`, `create_snapshot` (pure-Rust lightweight `factory-snap-<ts>-studio` tag when `FACTORY_ALLOW_WRITE=true`)
- `GET /integrations` — redacted OpenBao, LLM, notification, and blob-storage status

The Factory Studio UI also ships a dismissible **Guided Solo Onboarding Checklist**, expandable file previews, a **One-Click Snapshot** button, an **Uncompile Spec** confirmation flow, and a **Visual Field Builder** (no raw YAML required) supporting all 10 field types, `nullable`/`indexed`/`unique` toggles, enum values, optional workflow states, and an expandable advanced YAML editor. `compose.studio.yaml` hardens the sidecar with `read_only: true` + `tmpfs: [/tmp]`, and `factory-control` uses `hydrate_and_validate_config`, `require_auth_with_revocation`, `/readyz`, and standalone `check_openbao_health`. The API client enforces 30s fetch timeouts (`130s` for `studioDraftSpec`), omits `Content-Type` on bodyless requests, and broadcasts `"app:unauthorized"` on `401` responses while `App.tsx` updates `<meta name="theme-color">` dynamically with theme changes.

See also [Spec Compiler](SPEC_COMPILER.md), [Production Operations](PRODUCTION_OPS.md), and [Cognitive Engine](COGNITIVE_ENGINE.md).
