//! Property-based tests for `app-ml` hash embeddings and cosine similarity.

use app_ml::{DeterministicHashEmbedder, Embedder, cosine_similarity};
use proptest::prelude::*;

proptest! {
    #[test]
    fn hash_embedder_always_unit_norm_and_finite(
        text in "[a-zA-Z0-9]{1,20}( [a-zA-Z0-9]{1,20}){0,8}",
        dim in 4usize..=64,
    ) {
        let emb = DeterministicHashEmbedder::new("prop-hash", dim);
        let v = emb.embed(&text).expect("non-empty text embeds");
        prop_assert_eq!(v.len(), dim);
        prop_assert!(v.iter().all(|x| x.is_finite()));
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        // Signed hashing can cancel exactly to the zero vector on collisions (e.g. +1 and -1 in the same bucket).
        prop_assert!(
            norm == 0.0 || (norm - 1.0).abs() < 1e-4,
            "expected zero or unit norm, got norm={}",
            norm
        );
        if norm > 0.0 {
            let self_sim = cosine_similarity(&v, &v).expect("self cosine");
            prop_assert!((self_sim - 1.0).abs() < 1e-4, "self_sim={}", self_sim);
        }
    }

    #[test]
    fn cosine_similarity_is_symmetric_and_bounded(
        a in proptest::collection::vec(-10.0f32..10.0f32, 4..=16),
        seed in proptest::collection::vec(-10.0f32..10.0f32, 4..=16),
    ) {
        let len = a.len().min(seed.len());
        let va = &a[..len];
        let vb = &seed[..len];
        let na = va.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb = vb.iter().map(|x| x * x).sum::<f32>().sqrt();
        prop_assume!(na > 1e-3 && nb > 1e-3);
        let ab = cosine_similarity(va, vb).expect("ab");
        let ba = cosine_similarity(vb, va).expect("ba");
        prop_assert!((ab - ba).abs() < 1e-4);
        prop_assert!(ab.abs() <= 1.001);
    }
}
