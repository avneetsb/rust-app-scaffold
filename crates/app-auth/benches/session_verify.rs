//! Criterion benchmarks for `app-auth` HMAC session verification and API key comparison.

use app_auth::{AuthProvider, SingleOwnerAuth};
use app_config::AppConfig;
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

fn bench_auth_verify(c: &mut Criterion) {
    let Ok(cfg) = AppConfig::from_env() else {
        return;
    };
    let auth = SingleOwnerAuth::from_config(&cfg);
    let Ok((token, _)) = auth.login(&cfg.owner_username, cfg.owner_password.expose()) else {
        return;
    };
    c.bench_function("verify_session_hmac_sha256", |b| {
        b.iter(|| auth.verify_session(black_box(&token)))
    });
    let key = cfg.owner_api_key.expose().to_string();
    c.bench_function("verify_api_key_ct_sha256", |b| {
        b.iter(|| auth.verify_api_key(black_box(&key)))
    });
}

criterion_group!(benches, bench_auth_verify);
criterion_main!(benches);
