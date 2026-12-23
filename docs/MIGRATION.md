# Migration Guide

All schema changes are governed strictly by **SeaORM migrations** in `crates/app-migrations`.

1. Add a new file `crates/app-migrations/src/m000N_description.rs` implementing `MigrationTrait`.
2. Register it in `Migrator::migrations()` in `crates/app-migrations/src/lib.rs`.
3. Update matching entity definitions in `crates/app-db`.
4. Ensure both `up()` and `down()` are reversible and idempotent.
5. Run the `migrator` container (`docker compose up migrator`).
