//! Criterion benchmarks for `app-resilience` rate limiter and circuit breaker.

use app_resilience::{CircuitBreaker, RateLimiter};
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::Duration;

fn bench_resilience(c: &mut Criterion) {
    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        let limiter = RateLimiter::new(1_000_000, Duration::from_secs(60));
        c.bench_function("rate_limiter_check_with_remaining", |b| {
            b.iter(|| rt.block_on(limiter.check_with_remaining(black_box("bench-user"))))
        });

        let breaker = CircuitBreaker::new(5, Duration::from_secs(30));
        c.bench_function("circuit_breaker_allow_closed", |b| {
            b.iter(|| rt.block_on(breaker.allow()))
        });
    }
}

criterion_group!(benches, bench_resilience);
criterion_main!(benches);
