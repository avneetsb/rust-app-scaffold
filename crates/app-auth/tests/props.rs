//! Property-based tests for `app-auth` session token signing, tampering, and revocation.

use app_auth::{AuthProvider, SingleOwnerAuth, revoked_session_cache_key, token_fingerprint};
use app_config::AppConfig;
use app_core::SecretString;
use proptest::prelude::*;

proptest! {
    #[test]
    fn session_login_and_verify_round_trip(
        username in "[a-zA-Z0-9_.-]{1,24}",
        password in "[a-zA-Z0-9!@#$%]{8,24}",
        version in 1_u32..=100_u32
    ) {
        let mut cfg = AppConfig::for_tests();
        cfg.owner_username = username.clone();
        cfg.owner_password = SecretString::new(password.clone());
        cfg.owner_password_hash = None;
        cfg.auth_session_version = version;

        let auth = SingleOwnerAuth::from_config(&cfg);
        let (token, issued) = auth.login(&username, &password).expect("login ok");
        let verified = auth.verify_session(&token).expect("verify ok");
        prop_assert_eq!(verified.subject, issued.subject);
        prop_assert_eq!(verified.method, "session");
        prop_assert_eq!(token_fingerprint(&token).len(), 64);
        prop_assert!(revoked_session_cache_key(&token).starts_with("auth:revoked:"));
    }

    #[test]
    fn tampered_signature_or_version_bump_rejects_session(
        username in "[a-zA-Z0-9_]{1,16}",
        password in "[a-zA-Z0-9!@#$%]{12,24}",
        version in 1_u32..=50_u32
    ) {
        let mut cfg = AppConfig::for_tests();
        cfg.owner_username = username.clone();
        cfg.owner_password = SecretString::new(password.clone());
        cfg.owner_password_hash = None;
        cfg.auth_session_version = version;

        let auth = SingleOwnerAuth::from_config(&cfg);
        let (token, _) = auth.login(&username, &password).expect("login ok");

        let (payload, sig) = token.split_once('.').expect("dotted token");
        let flipped_char = if sig.starts_with('A') { 'B' } else { 'A' };
        let tampered = format!("{payload}.{flipped_char}{}", &sig[1..]);
        prop_assert!(auth.verify_session(&tampered).is_err());

        cfg.auth_session_version = version + 1;
        let bumped = SingleOwnerAuth::from_config(&cfg);
        prop_assert!(bumped.verify_session(&token).is_err());
    }
}
