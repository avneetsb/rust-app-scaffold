//! Criterion benchmarks for `app-cache` hot-path helpers and TTL-aware in-memory cache.

use app_cache::{CacheStore, InMemoryCache, jittered_ttl, validate_cache_write};
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

fn bench_cache_hotpath(c: &mut Criterion) {
    c.bench_function("jittered_ttl_60s", |b| {
        b.iter(|| jittered_ttl(black_box(60)))
    });

    let payload = "{\"id\":\"01900000-0000-7000-8000-000000000000\",\"name\":\"bench\"}";
    c.bench_function("validate_cache_write_small", |b| {
        b.iter(|| validate_cache_write(black_box(payload), black_box(60)))
    });

    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        let cache = InMemoryCache::default();
        let _ = rt.block_on(cache.set_raw("bench:k", payload, 60));
        c.bench_function("in_memory_cache_get_raw", |b| {
            b.iter(|| rt.block_on(cache.get_raw(black_box("bench:k"))))
        });
    }
}

criterion_group!(benches, bench_cache_hotpath);
criterion_main!(benches);
