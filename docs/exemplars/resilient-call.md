# Exemplar: Resilient External Call

Verified by [`crates/app-testkit/tests/exemplars.rs`](../../crates/app-testkit/tests/exemplars.rs).

## Pattern

Protect mutations and external API calls using `RateLimiter`, `CircuitBreaker`, and `check_or_store_idempotency` from `crates/app-resilience`.

```rust
let remaining = limiter.check_with_remaining("user-1").await?;
breaker.allow().await?;
if let Some(cached) = check_or_store_idempotency(&cache, "order-1", "{\"ok\":true}", 60).await? {
    return Ok(cached);
}
```
