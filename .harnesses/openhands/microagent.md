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

# OpenHands Microagent — Solo Software Factory v4

1. Connect the **20-tool stdio MCP v2 server** (`./scripts/mcp-stdio.sh`, configured in `.mcp.json`) or run `cargo factory context --task "<goal>" --focus <crate|service|ui> --budget 4000` (AST Context v4).
2. Run `cargo factory graph --symbol <name>` before modifying shared APIs.
3. For new entities/workflows, write `specs/<entity>.yaml`, run `cargo factory validate-spec`, then `cargo factory generate --spec specs/<entity>.yaml --apply`. Fill **only** `FACTORY_FILL_BEGIN/END` blocks.
4. Follow compile-tested patterns in `docs/exemplars/` and task cards in `.agent/cards/`.
5. Never construct raw DB, Redis, HTTP, or NATS clients outside `crates/app-pools`.
6. Never edit `@generated` files manually or weaken protected guardrails without explicit `Guardrail-Change:` authorization.
7. Isolate work via `cargo factory tx begin <slug> --from-origin` (never commit/push directly to protected `main`), or run `./scripts/agent-loop.sh --tx <slug> --open-pr "feat(scope): ..."`.
8. Verify with `./scripts/policy-proxy.sh --base origin/main && cargo factory verify --fast --json --repair-hints` and open a Conventional Commit PR via `cargo factory tx pr`.
