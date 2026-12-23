//! Criterion benchmark for cosine similarity scoring.

use app_ml::cosine_similarity;
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

fn bench_cosine_similarity(c: &mut Criterion) {
    let a: Vec<f32> = (0..128).map(|i| (i as f32) * 0.01).collect();
    let b: Vec<f32> = (0..128).map(|i| ((128 - i) as f32) * 0.01).collect();
    c.bench_function("cosine_similarity_128d", |bencher| {
        bencher.iter(|| cosine_similarity(black_box(&a), black_box(&b)))
    });
}

criterion_group!(benches, bench_cosine_similarity);
criterion_main!(benches);
