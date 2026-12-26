# Rust App Scaffold Wiki

Welcome to the official documentation wiki for **Enterprise Pure-Rust Application Scaffold (Solo Autonomous Software Factory)** — a purely containerized, 100% free open-source, libraries-first Rust `1.100.1` monorepo (**23 crates**, **6 microservices**, **dark-mode React 19 PWA**) built for solo operators and autonomous AI coding agents.

## Platform Architecture

```mermaid
flowchart LR
  User["Solo Operator (Dark-Mode PWA / API)"] --> Ingress["Caddy 2 Ingress (:8080) / Prod TLS"]
  Ingress --> UI["ui (React 19 + shadcn/ui + Factory Studio)"]
  Ingress --> API["api-gateway (Axum + app-auth + Audit + Export)"]
  Ingress --> ML["ml-service (Pure-Rust ML)"]
  Ingress --> Demo["scaffold-demo (Throwaway E2E + app-jobs)"]
  Ingress -. "profile: studio" .-> Studio["factory-control (:3099, AI Spec Drafter)"]
  Ingress -. "profile: obs" .-> Grafana["Grafana OSS (/grafana/)"]
  API --> DB["PostgreSQL 17 + pgvector"]
  API --> Redis["Valkey 8 (TTL + Jitter Cache)"]
  API --> NATS["NATS JetStream + DLQ"]
  API --> OpenBao["OpenBao (KVv2 Secrets)"]
  NATS --> Worker["event-worker (WritePool + Retention + Trash Purge)"]
  Worker --> DB
  GHCR["GHCR Multi-Arch (SBOM + SLSA + Cosign)"] -. "make up-ghcr" .-> UI
```

## Wiki Navigation

| Page | Covers |
|------|--------|
| [[Getting Started\|Getting-Started]] | Zero-compile `make up-ghcr`, local bootstrap, dynamic naming, dark-mode PWA, profiles |
| [[Architecture Overview\|architecture-overview]] | 23-crate layering DAG, hexagonal boundaries, 6 services, isolated network topology |
| [[Factory Studio & Blueprints\|Factory-Studio-and-Blueprints]] | Opt-in `factory-control` sidecar, Plain-English AI Spec Drafter, Blueprint Gallery, Time Machine |
| [[Production Solo Ops & GHCR\|Production-Solo-Ops-and-GHCR]] | `compose.prod.yaml` (OpenBao Raft+TLS, `tailnet`/`public`), **9 multi-arch GHCR images**, `deploy-solo.sh --pull`, `restore-drill.sh` |
| [[Day-2 Solo Runbooks\|Day-2-Solo-Runbooks]] | 6 copy-paste operational runbooks (backups, secrets, upgrades, incidents, local LLMs, multi-app) |
| [[Git Workflow & Branch Governance\|Git-Workflow-and-Branch-Governance]] | Zero-bypass GitHub Rulesets (incl. CodeQL `code_scanning`), immutable `v*` tags, `cargo factory tx pr/sync/gc`, local hooks |
| [[Engineering Guidelines & Pitfalls\|Engineering-Guidelines-and-Pitfalls]] | Caching, pooling, DB migrations, config drift, `WEBHOOK_SIGNING_SECRET`, **31 `syn` AST `arch-tests`** |
| [[Security, Secrets & Docker\|Security-Secrets-and-Docker]] | `app-auth`, OpenBao Raft+TLS, blocking Trivy (`exit-code: "1"`), Cosign/SBOM/SLSA, encrypted backups |
| [[Observability & Background Jobs\|Observability-and-Background-Jobs]] | `--profile obs`, 5 operational alerts, zero-SPOF Alertmanager fallback, `app-jobs` retention & trash purge |
| [[Software Factory & Lifecycle\|Software-Factory-and-Lifecycle]] | AST Context v4, Verifier v4 (12 checks), `graph`, **20-tool MCP v2**, `agent-loop.sh` v3, 22 behavioral evals |
| [[CI/CD & Operations\|CI-CD-and-Operations]] | `CI Gate`, Vitest UI tests, blocking Trivy + CodeQL ruleset, **9 GHCR images**, `pr-automerge.yml`, `wiki-sync.yml` |

## Quick Links

- [Repository on GitHub](https://github.com/avneetsb/rust-app-scaffold)
- [Releases & GHCR Packages](https://github.com/avneetsb/rust-app-scaffold/releases)
- [MIT / Apache-2.0 License](https://github.com/avneetsb/rust-app-scaffold/blob/main/LICENSE)
- [Canonical Agent Rules (`AGENTS.md`)](https://github.com/avneetsb/rust-app-scaffold/blob/main/AGENTS.md)
