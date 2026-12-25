# Exemplar: Durable Background Job Handler

Verified by [`crates/app-testkit/tests/exemplars.rs`](../../crates/app-testkit/tests/exemplars.rs).

## Pattern

Check `ctx.is_cancelled().await?`, report bounded progress updates, and unit-test with `InMemoryJobStore`.

```rust
#[async_trait]
impl JobHandler for SummaryHandler {
    fn kind(&self) -> &str { "exemplar.summary" }
    async fn execute(&self, ctx: JobContext, payload: serde_json::Value) -> AppResult<serde_json::Value> {
        if ctx.is_cancelled().await? {
            return Ok(serde_json::json!({ "cancelled": true }));
        }
        ctx.report_progress(100, "done").await?;
        Ok(serde_json::json!({ "echo": payload }))
    }
}
```
