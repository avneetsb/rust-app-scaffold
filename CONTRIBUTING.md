# Contributing

Thank you for contributing to this pure-Rust, 100% free open-source platform and Solo Autonomous Software Factory.

## Before You Start

1. Read [AGENTS.md](AGENTS.md), [docs/context/PROJECT_CONTEXT.md](docs/context/PROJECT_CONTEXT.md), [docs/context/PITFALLS_LEDGER.md](docs/context/PITFALLS_LEDGER.md), and [docs/lifecycle/AGENTIC_LIFECYCLE.md](docs/lifecycle/AGENTIC_LIFECYCLE.md).
2. Run `make install-hooks` so `.githooks/pre-commit` and `.githooks/pre-push` protect `main` and enforce docs freshness locally.
3. Create or claim an atomic task in Beads (`bd`) using [docs/templates/BEAD_TEMPLATE.md](docs/templates/BEAD_TEMPLATE.md) and query CodeGraph before implementing to avoid duplication.

## Pull Request & Auto-Merge Policy

`main` is strictly protected with zero admin bypass, linear history, squash-only merges, and three required checks (`CI Gate`, `Dependency, Secret & Posture Audit`, `PR Hygiene & Guardrail Check`).

1. **Branch from latest `origin/main`:** Use `cargo factory tx begin <slug> --from-origin` (or `git checkout -b feat/<slug> origin/main`).
2. **Use Conventional Commits:** PR titles must follow `feat(scope): ...`, `fix(scope): ...`, `docs: ...`, `chore: ...`, etc.
3. **Auto-Merge Rules (`.github/workflows/pr-automerge.yml`):**
   - Declarative policy lives in `infra/github/automerge-policy.json`.
   - Non-draft PRs authored by the repo owner with label **`auto-merge`** (or non-major `dependabot[bot]` PRs) automatically enable **squash auto-merge with branch deletion**.
   - Adding any blocking label (`do-not-merge`, `hold`, `wip`) or marking a PR as draft immediately disables auto-merge.
   - Fork PRs never auto-merge and require explicit maintainer review.
4. **Protected Guardrail Paths:** Changes to `deny.toml`, `scripts/check-architecture.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/src/lib.rs`, `.github/workflows/*`, or `infra/github/*` require the `allow-guardrail-change` label or repo owner `Guardrail-Change: <reason>` in the PR body.

## Architecture & Quality Rules

- Keep shared logic inside `crates/*` (libraries and helpers first); never cross-import `services/*`.
- Route all DB, Redis, HTTP, NATS, log, async, and write pools through `crates/app-pools`.
- Govern schema changes with `crates/app-migrations` and `crates/app-db` (`cargo factory check-migrations` clean).
- Keep all dependencies free open-source (`MIT OR Apache-2.0` dual license; `cargo deny check licenses`).
- Keep `.env.example` synced with `AppConfig` and regenerate contracts via `make contracts` when HTTP routes change.
- Follow structured Markdown + Mermaid diagram standards enforced by `./scripts/check-docs.sh` and update docs in the same commit (`./scripts/check-docs-freshness.sh --staged`).
- Run `make check` (`./scripts/check-all.sh`) and `cargo factory verify --json` before opening a PR.
- When cutting releases, follow [docs/RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md) (`./scripts/cut-release.sh --version X.Y.Z` + annotated `vX.Y.Z` tag).

## Community & Support

- Code of Conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- Security Reporting: [SECURITY.md](SECURITY.md)
- Getting Help: [.github/SUPPORT.md](.github/SUPPORT.md)
- Git Workflow: [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md)
