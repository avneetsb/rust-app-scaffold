# Software Factory Guide (Non-Technical Friendly, Engineering-Grade Output)

This repository is designed to operate as an **autonomous Software Factory**: a non-technical builder can describe an outcome in plain English, and any supported coding agent (Pi, Codex, Claude Code, Antigravity, GitHub Copilot) delivers tested, observable, scalable, well-documented software while preserving full current and historical context.

## Risk-Tiered Fast Tracks (All 18 Stages, Zero Unnecessary Gates)

Every request maps to the lightest tier that preserves correctness and architecture:

| Tier | Example Change | Required Stages (Lightweight vs Full) |
|------|----------------|----------------------------------------|
| **Tier 1 — Fast Track** | Typo, copy tweak, small bugfix, config tune | `intake → research (CodeGraph) → build → test → verify → close` (auto-collapses RFC/SPEC/prototype/benchmark!) |
| **Tier 2 — Standard Feature** | New API endpoint, UI screen, background job | Full 18 stages using lightweight inline Bead notes; RFC/SPEC required only if contracts change |
| **Tier 3 — Architectural** | New microservice, DB engine change, auth/security model | Full 18 stages with written RFC, SPEC, ADR, prototype spike, benchmark, and explicit review |

## Keeping Context Fresh Without Token Bloat
Every agent starts any session by reading just **three tiny files**:
1. [AGENTS.md](../../AGENTS.md) — non-negotiable rules.
2. [PROJECT_CONTEXT.md](../context/PROJECT_CONTEXT.md) — live map of crates, services, DB, routes, and metrics.
3. [DECISION_LEDGER.md](../context/DECISION_LEDGER.md) — compact history of *why* decisions were made.

Run `./scripts/refresh-context.sh` (or `make refresh-context`) after structural changes to regenerate `.context/repo-snapshot.md` automatically.

## Plain-English Feature Intake
```bash
./scripts/new-feature.sh "Add CSV invoice export scheduled every night" --tier standard
```
This prepares a structured starter prompt and optional RFC/SPEC stub without slowing down delivery.
