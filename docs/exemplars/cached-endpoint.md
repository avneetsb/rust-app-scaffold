# Exemplar: Cached Endpoint Loader

Verified by [`crates/app-testkit/tests/exemplars.rs`](../../crates/app-testkit/tests/exemplars.rs).

## Pattern

Always use `get_or_load_json` with `jittered_ttl(...)` (`> 0`, `<= 1 MiB`) instead of raw Redis commands or static TTLs.

```rust
let loaded = get_or_load_json(cache.as_ref(), "report:q1", jittered_ttl(60), || async {
    Ok(serde_json::json!({ "status": "ready" }))
})
.await?;
```
