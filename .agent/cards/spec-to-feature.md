# Card: Spec-to-Feature (Vertical-Slice Compiler)

Use this card whenever adding a new entity, CRUD API, workflow, or UI tab.

1. Write `specs/<entity>.yaml` following `specs/schema.json` (see `specs/examples/expense.yaml`).
2. Validate: `cargo factory validate-spec --spec specs/<entity>.yaml --json`
3. Preview: `cargo factory generate --spec specs/<entity>.yaml`
4. Apply: `cargo factory generate --spec specs/<entity>.yaml --apply`
5. Fill **only** `FACTORY_FILL_BEGIN(...)` .. `FACTORY_FILL_END(...)` slots (never edit generated boilerplate or delete `FACTORY_ANCHOR:*` comments).
6. Refresh contracts: `cargo factory openapi-export && cargo factory codegen-ts`
7. Verify: `cargo factory verify --fast --json`
