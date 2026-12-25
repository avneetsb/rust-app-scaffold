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
---

# OpenHands Microagent — Solo Software Factory (v2)

1. Connect the stdio MCP server (`cargo factory mcp`, defined in `.harnesses/mcp.json`) or run `cargo factory context --task "<goal>" --focus <crate> --budget 4000`.
2. For new entities/workflows, write `specs/<entity>.yaml`, run `cargo factory validate-spec`, then `cargo factory generate --spec specs/<entity>.yaml --apply`. Fill **only** `FACTORY_FILL_BEGIN/END` blocks.
3. Follow compile-tested patterns in `docs/exemplars/` and task cards in `.agent/cards/`.
4. Never construct raw DB, Redis, HTTP, or NATS clients outside `crates/app-pools`.
5. Never edit files marked `@generated` or weaken `deny.toml` / `scripts/check-architecture.sh`.
6. Isolate risky changes in `cargo factory tx begin <slug>` (or run `./scripts/agent-loop.sh`).
7. Verify with `./scripts/policy-proxy.sh && cargo factory verify --fast --json --repair-hints` and follow every `HINT [...]` before finishing.
