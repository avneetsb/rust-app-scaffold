//! Property-based tests for `app-core` domain bounds and secret redaction.

use app_core::{PageRequest, SecretString, validate_non_empty};
use proptest::prelude::*;

proptest! {
    #[test]
    fn page_request_validate_never_panics_and_enforces_bounds(page in 0u64..1000, per_page in 0u64..500) {
        let req = PageRequest { page, per_page };
        match req.validate() {
            Ok((offset, limit)) => {
                prop_assert!(page >= 1);
                prop_assert!((1..=100).contains(&limit));
                prop_assert_eq!(offset, (page - 1).saturating_mul(limit));
            }
            Err(_) => {
                prop_assert!(page == 0 || per_page == 0 || per_page > 100);
            }
        }
    }

    #[test]
    fn validate_non_empty_trims_and_bounds(input in "\\PC{0,80}", max_len in 1usize..=64) {
        match validate_non_empty("field", &input, max_len) {
            Ok(cleaned) => {
                prop_assert!(!cleaned.is_empty());
                prop_assert_eq!(cleaned.as_str(), cleaned.trim());
                prop_assert!(cleaned.len() <= max_len);
            }
            Err(_) => {
                let t = input.trim();
                prop_assert!(t.is_empty() || t.len() > max_len);
            }
        }
    }

    #[test]
    fn secret_string_never_leaks_in_debug_or_display(secret in "[A-Za-z0-9_!@#]{8,40}") {
        let wrapped = SecretString::new(secret.clone());
        let dbg = format!("{wrapped:?}");
        let disp = format!("{wrapped}");
        prop_assert!(!dbg.contains(&secret));
        prop_assert!(!disp.contains(&secret));
    }
}
