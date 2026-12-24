# Micro-Card: Add a Background or Scheduled Job
1. Implement `app_jobs::JobHandler` (`fn kind(&self) -> &str` + `async fn execute(ctx, payload)`).
2. Periodically check `ctx.is_cancelled().await?` and call `ctx.report_progress(pct, msg).await?`.
3. Register handler in `JobRegistry::register(...)`.
4. Unit test with `InMemoryJobStore` + `AsyncTaskPool::new(4)`.
