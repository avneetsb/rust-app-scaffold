# Adding New Features

1. Create a root Bead (`bd`) and follow the 18-stage lifecycle ([AGENTIC_LIFECYCLE.md](lifecycle/AGENTIC_LIFECYCLE.md)).
2. Query CodeGraph to confirm whether an existing crate/helper can be extended.
3. Decompose recursively into atomic `< 5 min` leaf beads.
4. Put domain logic, traits, ORM entities, and migrations in `crates/*`.
5. Wire thin HTTP/queue handlers in `services/*` with `utoipa` OpenAPI annotations.
6. Add tests with `app-testkit`, update docs/CHANGELOG, and run `make check`.
