# Micro-Card: Safe Migration Checklist (AST Linter Enforced)
- File: `crates/app-migrations/src/m000N_<desc>.rs`
- Must use `IF NOT EXISTS` / `IF EXISTS` for idempotency.
- Both `up()` and `down()` must succeed cleanly.
- Never alter historical already-applied migrations; add a new numbered migration instead.
- Never emit `DROP TABLE`, `DROP COLUMN`, `TRUNCATE`, unbounded `DELETE FROM`, `Table::drop()`, or `SET NOT NULL` without statement-scoped `DEFAULT` inside `up()`.
- Suppress an intentional destructive statement only with a **statement-scoped** `MIGRATION_ALLOW_DESTRUCTIVE` comment immediately above that statement.
- Document new migration prefix in `docs/MIGRATION.md` and run `cargo factory check-migrations --strict`.
