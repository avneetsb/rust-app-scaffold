---
name: rust-software-factory
type: repo
triggers:
  - rust
  - crate
  - service
  - migration
  - spec
  - ui
  - job
  - workflow
  - pr
  - release
---

# OpenHands Microagent — Solo Software Factory (v3)

1. Connect the **14-tool stdio MCP server** (`cargo factory mcp`, defined in `.harnesses/mcp.json`) or run `cargo factory context --task "<goal>" --focus <crate> --budget 4000` (AST Context v3).
2. For new entities/workflows, write `specs/<entity>.yaml`, run `cargo factory validate-spec`, then `cargo factory generate --spec specs/<entity>.yaml --apply`. Fill **only** `FACTORY_FILL_BEGIN/END` blocks.
3. Follow compile-tested patterns in `docs/exemplars/` and task cards in `.agent/cards/` (incl. `add-integration.md` and `worktree-pr.md`).
4. Never construct raw DB, Redis, HTTP, or NATS clients outside `crates/app-pools`.
5. Never edit files marked `@generated` or weaken `deny.toml`, `scripts/check-architecture.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/src/lib.rs`, `.github/workflows/*`, or `infra/github/*` without explicit `Guardrail-Change:` authorization.
6. Isolate work via `cargo factory tx begin <slug> --from-origin` (never commit/push directly to protected `main`), or run `./scripts/agent-loop.sh --tx <slug> --open-pr "feat(scope): ..."`.
7. Verify with `./scripts/policy-proxy.sh && cargo factory verify --fast --json --repair-hints` (includes `migrations` & `openapi_drift` in full mode) and open a Conventional Commit PR via `cargo factory tx pr`.
