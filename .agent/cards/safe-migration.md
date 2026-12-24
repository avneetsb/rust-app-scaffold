# Micro-Card: Safe Migration Checklist
- File: `crates/app-migrations/src/m000N_<desc>.rs`
- Must use `IF NOT EXISTS` / `IF EXISTS` for idempotency.
- Both `up()` and `down()` must succeed cleanly.
- Never alter historical already-applied migrations; add a new numbered migration instead.
