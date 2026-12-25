# GitHub Wiki Sources

All Markdown files in `docs/wiki/` (except this `README.md`) are automatically synced to the live [GitHub Wiki](https://github.com/avneetsb/rust-app-scaffold/wiki) whenever commits touching `docs/wiki/**` land on `main` (via `.github/workflows/wiki-sync.yml`).

## Pages

- `Home.md` — Wiki landing page with architecture diagram & navigation table
- `Getting-Started.md` — Zero-compile `make up-ghcr`, local bootstrap, dynamic naming, dark-mode PWA
- `architecture-overview.md` — 23-crate DAG, 6 microservices, hexagonal boundaries & network isolation
- `Factory-Studio-and-Blueprints.md` — Opt-in `factory-control` sidecar, AI Spec Drafter & Time Machine
- `Production-Solo-Ops-and-GHCR.md` — Production overlays (`tailnet`/`public`), GHCR pull, backups & drills
- `Git-Workflow-and-Branch-Governance.md` — Zero-bypass rulesets, `cargo factory tx pr/sync/gc` & hooks
- `Engineering-Guidelines-and-Pitfalls.md` — Pitfall prevention rules & 30 `arch-tests`
- `Security-Secrets-and-Docker.md` — Auth, OpenBao hydration, Trivy SARIF, SBOM/SLSA/Cosign & hardening
- `Observability-and-Background-Jobs.md` — `--profile obs`, Alertmanager forwarding & `app-jobs` maintenance
- `Software-Factory-and-Lifecycle.md` — AST Context v3, Verifier v3, 14-tool MCP, `agent-loop.sh` v2 & evals
- `CI-CD-and-Operations.md` — `CI Gate`, `pr-hygiene.yml`, `release.yml`, `ghcr-cleanup.yml` & `wiki-sync.yml`
- `_Sidebar.md` / `_Footer.md` — Remote GitHub Wiki navigation chrome
