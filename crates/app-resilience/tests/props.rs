//! Property-based tests for `app-resilience` rate limiter exact quota enforcement.

use app_core::AppError;
use app_resilience::RateLimiter;
use proptest::prelude::*;
use std::time::Duration;

proptest! {
    #[test]
    fn rate_limiter_allows_exact_quota_then_429(quota in 1u32..=15) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let limiter = RateLimiter::new(quota, Duration::from_secs(60));
            for i in 0..quota {
                let remaining = limiter.check_with_remaining("prop-key").await.expect("allowed");
                assert_eq!(remaining, quota - i - 1);
            }
            let err = limiter.check_with_remaining("prop-key").await.expect_err("rate limited");
            assert!(
                matches!(err, AppError::RateLimited { retry_after_secs, .. } if retry_after_secs >= 1),
                "expected RateLimited, got {err:?}"
            );
        });
    }
}
