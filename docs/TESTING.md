# Testing

Run all tests inside the containerized toolchain (zero host dependency):

```bash
make test
make check   # Includes arch, docs, lifecycle, fmt, clippy, deny, and tests
```

## Testing Layers
- **Unit tests:** Co-located in `crates/*` using `app-testkit` fakes (`InMemoryCache`, `RecordingPublisher`, `InMemorySecretProvider`).
- **Contract/OpenAPI tests:** Compile-time schema derivation via `utoipa`.
- **Benchmarks:** Criterion benchmarks in `crates/app-ml/benches/similarity.rs` (`make bench`).
- **CI Integration:** GitHub Actions validates full checks and builds all 4 service Docker images.
