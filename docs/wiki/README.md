# Project Wiki

Evergreen deep-dive articles explaining how the platform works end-to-end. These pages are mirrored automatically to the remote [GitHub Wiki](https://github.com/avneetsb/rust-app-scaffold/wiki) via `.github/workflows/wiki-sync.yml`. Use [WIKI_TEMPLATE.md](../templates/WIKI_TEMPLATE.md) for new entries.

## Index

- [Home](Home.md) — Landing page & architecture overview
- [Getting Started](Getting-Started.md) — Zero-host Docker setup, dark-mode UI, profiles
- [Architecture Overview](architecture-overview.md) — Crate DAG & network topology
- [Engineering Guidelines & Pitfalls](Engineering-Guidelines-and-Pitfalls.md) — All 10 pitfall areas & automated gates
- [Security, Secrets & Docker](Security-Secrets-and-Docker.md) — Auth, OpenBao, hardening & backups
- [Observability & Background Jobs](Observability-and-Background-Jobs.md) — `--profile obs` & `app-jobs`
- [Software Factory & Lifecycle](Software-Factory-and-Lifecycle.md) — 18-stage lifecycle, `cargo factory`, pre-commit rules
- [CI/CD & Operations](CI-CD-and-Operations.md) — GitHub Actions, Dependabot & day-2 ops
- Layout partials: `_Sidebar.md`, `_Footer.md`
