//! Property-based tests for `app-webhooks` HMAC-SHA256 signing and replay-safe verification.

use app_core::SecretString;
use app_webhooks::{sign_webhook_payload, verify_webhook_signature};
use chrono::Utc;
use proptest::prelude::*;

proptest! {
    #[test]
    fn sign_and_verify_round_trips_arbitrary_payloads(
        secret_raw in "[a-zA-Z0-9_-]{8,48}",
        body in prop::collection::vec(any::<u8>(), 0..256),
        skew in -120_i64..=120_i64
    ) {
        let secret = SecretString::new(secret_raw);
        let ts = Utc::now().timestamp() + skew;
        let sig = sign_webhook_payload(&secret, ts, &body).expect("sign ok");
        prop_assert!(sig.starts_with("v1="));
        prop_assert!(verify_webhook_signature(&secret, ts, &sig, &body, 300).is_ok());
    }

    #[test]
    fn flipping_any_payload_byte_breaks_verification(
        secret_raw in "[a-zA-Z0-9_-]{8,32}",
        mut body in prop::collection::vec(any::<u8>(), 1..128),
        idx_seed in any::<usize>()
    ) {
        let secret = SecretString::new(secret_raw);
        let ts = Utc::now().timestamp();
        let sig = sign_webhook_payload(&secret, ts, &body).expect("sign ok");
        let idx = idx_seed % body.len();
        body[idx] ^= 0xFF;
        prop_assert!(verify_webhook_signature(&secret, ts, &sig, &body, 300).is_err());
    }

    #[test]
    fn extreme_or_stale_timestamps_never_panic_and_are_rejected(
        ts in prop_oneof![
            Just(i64::MIN),
            Just(i64::MAX),
            Just(0_i64),
            1_000_000_i64..=1_500_000_i64
        ],
        body in prop::collection::vec(any::<u8>(), 0..64)
    ) {
        let secret = SecretString::new("whsec-prop-secret");
        let sig = sign_webhook_payload(&secret, ts, &body).expect("sign ok");
        prop_assert!(verify_webhook_signature(&secret, ts, &sig, &body, 300).is_err());
    }
}
