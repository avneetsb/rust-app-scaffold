# Adding New Features

Follow this repeatable recipe (also summarized in `.agent/cards/*.md`) to ship features safely in a solo software factory.

## Step-by-Step Checklist

1. Create a root Bead (`bd`) and pick the right risk tier from [SOFTWARE_FACTORY.md](factory/SOFTWARE_FACTORY.md).
2. Bootstrap minimal context: `cargo factory context --task "<goal>" --budget 4000`, read [PROJECT_CONTEXT.md](context/PROJECT_CONTEXT.md) and [PITFALLS_LEDGER.md](context/PITFALLS_LEDGER.md).
3. Query CodeGraph to confirm whether an existing crate/helper can be extended.
4. Decompose non-trivial work recursively into atomic `< 5 min` leaf beads.
5. Put domain logic, traits, ORM entities, and migrations in `crates/*` — prefer the [Declarative Spec Compiler](SPEC_COMPILER.md) (`cargo factory validate-spec` -> `cargo factory generate --spec specs/<entity>.yaml --apply`, or `scaffold-service` / `scaffold-adapter` / `scaffold-job` / `scaffold-ui-page`) and implement custom logic strictly inside `FACTORY_FILL` markers.
6. Wire thin HTTP/queue handlers in `services/*` with `utoipa` annotations, `app-auth`, `app_http::observe_router`, and `app_http::shutdown_signal`.
7. If config or routes changed, run `make env-sync` and `make contracts`.
8. Add tests with in-memory fakes, update docs (incl. Mermaid diagrams if touching core architecture) & `CHANGELOG.md`, and pass `make check`.
