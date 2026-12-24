---
name: rust-software-factory
type: repo
triggers:
  - rust
  - crate
  - service
  - migration
  - ui
  - job
---

# OpenHands Microagent — Solo Software Factory

1. Before editing, run `cargo factory context --task "<goal>" --budget 4000` and read the relevant card in `.agent/cards/`.
2. Never write boilerplate manually when `cargo factory` provides a generator.
3. Never construct raw DB, Redis, HTTP, or NATS clients outside `crates/app-pools`.
4. Never edit files marked `@generated` or weaken `deny.toml` / `scripts/check-architecture.sh`.
5. After every edit, run `./scripts/policy-proxy.sh && cargo factory verify` and fix all reported lines before finishing.
