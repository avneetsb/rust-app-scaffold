# CI/CD & Operations

All local quality gates mirror GitHub Actions workflows so issues are caught before push.

## Workflow Overview

```mermaid
flowchart LR
  Push["Push / PR to main"] --> Checks["CI: checks (arch, docs, freshness, fmt, clippy, test, benches, OpenAPI, deny)"]
  Push --> Infra["CI: lint-infra (shellcheck, yamllint, hadolint)"]
  Push --> UI["CI: ui-build (typecheck, lint, build, Docker)"]
  Checks --> Matrix["CI: docker-build (5 Rust service images)"]
  Infra --> Matrix
  UI --> Matrix
  Push --> Sec["Security (cargo-deny, all-features, npm audit, posture)"]
  Push --> Wiki["Wiki Sync (docs/wiki/ -> .wiki.git)"]
```

## Workflows & Automation

| File | Purpose |
|------|---------|
| `.github/workflows/ci.yml` | Full Rust, architecture, docs freshness, Mermaid, infra linters (incl. `compose.test.yaml` & `evals/run-eval.sh`), OpenAPI drift, `remove-demo` smoke, UI, and 5-service Docker build |
| `.github/workflows/security.yml` | Weekly + push/PR security audit (`cargo-deny`, `--all-features`, `npm audit`, secret & Compose posture checks) |
| `.github/workflows/wiki-sync.yml` | Mirrors `docs/wiki/*.md` to the remote GitHub Wiki on push to `main` |
| `.github/workflows/release.yml` | Full validation and release build on `v*` tags |
| `.github/dependabot.yml` | Grouped weekly updates for Cargo, npm (`/ui`), Docker, and GitHub Actions |
| `.github/CODEOWNERS` | Default reviewer ownership |

## Common Operations

- `make install-hooks` — install `.githooks/pre-commit`
- `make env-sync` — non-destructively sync `.env` from `.env.example`
- `make contracts` — regenerate OpenAPI 3.1 JSON + UI TypeScript types
- `make backup` / `make restore ARCHIVE=...` — 1-click DB + `blobs_data` snapshot/restore
- `make remove-demo` / `make remove-demo APPLY=1` — preview or delete throwaway `Scaffold Demo`
