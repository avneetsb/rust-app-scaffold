# Enterprise Pure-Rust Application Scaffold (Solo Autonomous Software Factory)

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust 1.100.1 / Edition 2024](https://img.shields.io/badge/rust-1.100.1%20(Edition%202024)-orange.svg)](rust-toolchain.toml)
[![100% Free OSS](https://img.shields.io/badge/dependencies-100%25%20Free%20OSS-success.svg)](deny.toml)
[![Containerized](https://img.shields.io/badge/runtime-Docker%20Compose%20Only-2496ED.svg)](compose.yaml)
[![GHCR Multi-Arch](https://img.shields.io/badge/GHCR-amd64%20%7C%20arm64-2088FF.svg)](docs/RELEASE_PROCESS.md)
[![OpenAPI 3.1](https://img.shields.io/badge/OpenAPI-3.1-6BA539.svg)](docs/API.md)

A **purely containerized, 100% free open-source, libraries-first Rust monorepo** built for a **solo operator running an autonomous Software Factory**. Describe outcomes in plain English and let local or low-cost coding agents (Pi, Codex, Claude Code, Antigravity, GitHub Copilot, DeepSeek Harness, OpenHands) ship tested, authenticated, observable, durable, well-documented microservices backed by strict hexagonal architecture, zero-bypass branch governance, and multi-arch GHCR releases.

---

## Architecture Overview

```mermaid
flowchart LR
  User["Solo Operator (Browser / PWA / API)"] --> Ingress["Caddy 2 Ingress (:8080) / Prod TLS (--profile public or tailnet)"]
  Ingress --> UI["ui (React 19 + shadcn/ui + Factory Studio)"]
  Ingress --> API["api-gateway (Axum + app-auth + Audit + Export)"]
  Ingress --> ML["ml-service (Pure-Rust ML + app-auth)"]
  Ingress --> Demo["scaffold-demo (Throwaway E2E + app-jobs)"]
  Ingress -. "profile: studio (localhost)" .-> Studio["factory-control (:3099, AI Spec Drafter)"]
  Ingress -. "profile: obs" .-> Grafana["Grafana OSS (/grafana/)"]

  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Redis["Valkey 8 (Redis RESP3)"]
  API --> NATS["NATS JetStream"]
  API --> OpenBao["OpenBao (Raft + TLS in Prod)"]
  API --> Blobs["blobs_data Volume (app-storage)"]

  Studio --> DB
  Studio --> OpenBao
  Studio -. "optional LLM" .-> Ollama["Ollama (--profile llm)"]

  Demo --> DB
  Demo --> Redis
  Demo --> NATS
  Demo --> OpenBao
  Demo --> Blobs

  NATS --> Worker["event-worker (WritePool + Retention + Trash Purge)"]
  Worker --> DB

  API -. "OTLP when obs enabled" .-> Tempo["Grafana Tempo"]
  ML -. "OTLP when obs enabled" .-> Tempo
  Demo -. "OTLP when obs enabled" .-> Tempo
  Worker -. "OTLP when obs enabled" .-> Tempo

  Prom["Prometheus"] --> API
  Prom --> ML
  Prom --> Worker
  Prom --> Demo
  Prom --> Studio
  Prom --> Alert["Alertmanager -> api-gateway -> app-notify (+ fallback)"]
  Grafana --> Prom
  Grafana --> Tempo
  Grafana --> Alert

  API --> Egress["Envoy 1.40 Egress Proxy (HTTPS Allowlist)"]
  ML --> Egress
  GHCR["GHCR Multi-Arch Packages (SBOM + SLSA + Cosign)"] -. "make up-ghcr" .-> UI
```

## Quick Start (Zero Host Toolchain Dependency)

Only **Docker Engine + Docker Compose v2** is required on the host machine.

```bash
# 1. Zero-compile fast start using signed multi-arch GHCR images
make up-ghcr

# 2. Or build locally & bootstrap (syncs .env non-destructively from .env.example)
make bootstrap

# 3. Install local Git guardrails (blocks direct commits/pushes to main)
make install-hooks

# 4. (Optional) Rename monorepo & microservices before creating a new app
./scripts/init-project.sh \
  --project acme-platform \
  --api orders-api \
  --worker billing-worker \
  --ml recs-ml \
  --migrator schema-migrator \
  --ui web-console \
  --demo acme-demo

# 5. Optional overlays & profiles
make up-obs           # Prometheus + Grafana + Tempo + Alertmanager
make up-llm           # Local Ollama LLM inference (--profile llm)
make up-studio        # Interactive Factory Studio control plane (127.0.0.1:3099)
make up-prod-tailnet  # Hardened production stack over private Tailscale HTTPS
make up-prod-public   # Hardened production stack with Caddy Let's Encrypt TLS

# 6. Branch-protected development via isolated worktrees & pull requests
cargo factory tx begin my-feature --from-origin
cargo factory tx pr my-feature --title "feat(api): add widget endpoint" --auto-merge

# 7. Run every architecture, docs, Mermaid, lifecycle, migration, OSS license, and test gate
make check
```

## Live Endpoints (All Routed via Caddy Ingress)

| Surface | URL | Profile |
|---------|-----|---------|
| **UI Console (Overview, Items, Jobs, Storage, ML, API, Design System, Factory Studio, Scaffold Demo)** | `http://127.0.0.1:8080/` | Lean (Default) |
| **API Gateway Health / Readiness / Metrics** | `http://127.0.0.1:8080/healthz`, `/readyz`, `/metrics` | Lean (Default) |
| **OpenAPI 3.1 Specs** | `/openapi.json`, `/openapi/ml.json`, `/openapi/demo.json` | Lean (Default) |
| **Factory Studio Control Plane** | `http://127.0.0.1:3099/` (or `/studio-api/*` in dev) | `--profile studio` |
| **Grafana Dashboards & Tempo Traces** | `http://127.0.0.1:8080/grafana/` | `--profile obs` |
| **Prometheus Metrics & Rules** | `http://127.0.0.1:8080/prometheus/` | `--profile obs` |
| **Alertmanager (Forwarding to `app-notify`)** | `http://127.0.0.1:8080/alerts/` | `--profile obs` |
| **Local LLM Inference (Ollama)** | `http://127.0.0.1:11434/` | `--profile llm` |

## Feature Matrix

| Requirement | Implementation |
|-------------|----------------|
| **Pure Rust, Zero Host Deps** | Pinned `Rust 1.100.1` (Edition 2024), multi-stage non-root Dockerfiles with BuildKit cache mounts + OCI labels |
| **Libraries-First Monorepo** | **23 workspace crates** (`21` foundation/testkit crates + `xtask` + `arch-tests`) and **6 thin Rust microservices** (`api-gateway`, `event-worker`, `ml-service`, `migrator`, `factory-control`, `scaffold-demo`) + `ui` |
| **Enforced Connection Pooling** | `crates/app-pools` owns DB (startup retry), Redis/Valkey, HTTP (`no_proxy`), NATS (startup retry), Async Semaphore, Batched `WritePool` (`submit_or_return` backpressure NAK), and `LogPoolGuard` |
| **Hybrid Single-Machine DB** | PostgreSQL 17 + `pgvector` + partitioned `telemetry_events` (auto-pruned via `TELEMETRY_RETENTION_DAYS`) + BRIN + OLAP materialized view + `m0001..m0006` reversible SeaORM migrations |
| **Auth, Secrets & Webhooks** | `app-auth` (Argon2id + CSPRNG HMAC-SHA256 + `X-API-Key` + `Authorization: ApiKey` + CSRF), **OpenBao Raft+TLS** in prod (`init-openbao-prod.sh`), `app-webhooks` (dedicated `WEBHOOK_SIGNING_SECRET`, overflow-safe replay window) |
| **Audit, Trash Bin & Data Bridge** | `app-audit` (immutable `audit_logs` + 30-day `trash_bin` restore + daily purge job) & `app-io` (RFC 4180 CSV/JSON/NDJSON, paginated export up to 10,000 rows) |
| **Background & Scheduled Jobs** | `app-jobs` (SeaORM `FOR UPDATE SKIP LOCKED`, interval/cron, cancellation, retries, stale-lock recovery, graceful shutdown) |
| **Hexagonal LLM & Studio** | `app-llm` (Ollama / OpenAI-compatible / Anthropic / InMemory) + `factory-control` (`--profile studio`, disabled in production, Plain-English AI Spec Drafter + deterministic fallback) |
| **Software Factory v5** | AST Context v4, Verifier v4 (12 checks + Clippy JSON + read-only OpenAPI drift + `cargo-deny`), `cargo factory graph`, `cargo factory patch`, `cargo factory uncompile`, **22-tool stdio MCP v3 server** (`resources/*`, `prompts/*`), hardened `agent-loop.sh --sandbox --tx`, multi-provider `llm-harness.sh`, **Spec Compiler v3**, **22 behavioral eval tasks**, **32 `syn` AST `arch-tests`** |
| **Strict Git Governance** | Zero-bypass GitHub Rulesets (`main-strict-pr-only` + native **CodeQL `code_scanning`** + `immutable-release-tags`), squash-only linear history, `pr-hygiene.yml`, `pr-automerge.yml`, blocking Trivy FS + **image** scans (`exit-code: "1"`, `ignore-unfixed: true`), `.githooks/pre-commit` + `.githooks/pre-push`, PR-native `cargo factory tx pr/sync/gc` |
| **Multi-Arch GHCR & Releases** | `.github/workflows/release.yml` publishes **9 native `amd64`/`arm64` images** (8 after `remove-demo.sh`) to `ghcr.io` with blocking Trivy image scans, SPDX SBOM, SLSA provenance, keyless Cosign signatures, templated release notes, `rollback.yml`, and `compose.ghcr.yaml` (`make up-ghcr`) |
| **Production Solo Ops** | `compose.prod.yaml` (OpenBao Raft+TLS, `--profile tailnet` & `--profile public`, pinned infra tags, resource limits, `read_only`), `--profile backup` (**Restic + rclone**), `scripts/doctor-prod.sh`, `scripts/deploy-solo.sh` (`--pull`, `--verify-signatures`, GHCR `:rollback`), `scripts/backup.sh` (OpenBao Raft snapshot + encrypted `.env` + `.sha256`), `scripts/restore-drill.sh`, **6 Solo Day-2 Runbooks** |
| **UI & Offline PWA Shell** | React 19 + Vite 6 + Tailwind v4 + [shadcn/ui](https://github.com/shadcn-ui/ui) + [AllShadcn](https://allshadcn.com/), dark-mode default, PWA v2 shell bypassing `/api/*`, production `ItemsView`/`JobsView`/`StorageView`, zero-CLI Visual Field Builder, `ErrorBoundary`, Vitest unit tests |
| **Throwaway E2E Demo** | **`Scaffold Demo`** (`services/scaffold-demo`) — remove cleanly via `./scripts/remove-demo.sh --apply` |
| **Multi-Agent Lifecycle** | `AGENTS.md` + 5 mirrors (`CLAUDE.md`, `.github/copilot-instructions.md`, `.pi/rules.md`, `.codex/instructions.md`, `.antigravity/rules.md`) + `.harnesses/*` + `.agent/cards/*` |

## Solo Factory Operations

```bash
make contracts          # Export OpenAPI 3.1 JSON specs & regenerate TypeScript DTOs
make env-sync           # Non-destructively append missing .env.example keys into .env
make verify             # Compact Software Factory Verifier v4 (12 checks + repair hints)
make graph              # Pure-Rust workspace dependency & symbol blast-radius graph
make check-migrations   # Syn AST analyzer for destructive SQL in migration up() methods
make doctor             # Plain-English stack, .env, contract & transaction health check
make snapshot           # Reversible Git + DB safety snapshot
make restore-drill      # Verify backup archive integrity inside ephemeral tmpfs Postgres
make deploy-solo        # Zero-downtime deploy with :rollback tags, health gate & rollback
make doctor-prod        # Zero-secret-leak production readiness audit
make cut-release        # Prepare SemVer release (VERSION=1.2.0, syncs Cargo.lock & package-lock)
make mcp                # Launch 22-tool stdio MCP v3 server for agent harnesses
```

## Documentation Suite

Start at [docs/README.md](docs/README.md) or browse the live [GitHub Wiki](https://github.com/avneetsb/rust-app-scaffold/wiki). Key guides:

- [docs/runbooks/README.md](docs/runbooks/README.md) — **6 Solo Day-2 Operational Runbooks**
- [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md) — Strict PR-only rulesets & `cargo factory tx` workflow
- [docs/RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md) — Multi-arch GHCR publishing, Cosign, SBOM & `cut-release.sh`
- [docs/FACTORY_STUDIO.md](docs/FACTORY_STUDIO.md) — Opt-in interactive studio & AI Spec Drafter
- [docs/PRODUCTION_OPS.md](docs/PRODUCTION_OPS.md) — Tailscale/Caddy prod overlays, backups & restore drills
- [docs/POWER_USER_TOOLKIT.md](docs/POWER_USER_TOOLKIT.md) — Migration linter, CSV/JSON/NDJSON I/O, audit, trash, webhooks & PWA
- [docs/ENGINEERING_GUIDELINES.md](docs/ENGINEERING_GUIDELINES.md) — Pooling, caching, SQL, config drift & testing rules
