# Exemplar: Hexagonal Port & Adapter

Verified by [`crates/app-testkit/tests/exemplars.rs`](../../crates/app-testkit/tests/exemplars.rs).

## Pattern

Always program against trait ports (`BlobStore`, `CacheStore`, `EventPublisher`, `Notifier`) in domain/service code so production adapters and in-memory unit-test fakes swap cleanly.

```rust
let store: Arc<dyn BlobStore> = Arc::new(InMemoryBlobStore::default());
store.put("reports/q1.txt", b"ok".to_vec()).await?;
let bytes = store.get("reports/q1.txt").await?;
```
