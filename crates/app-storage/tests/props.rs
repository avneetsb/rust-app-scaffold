//! Property-based tests proving `LocalFsBlobStore` blocks path traversal and absolute keys.

use app_core::AppError;
use app_storage::{BlobStore, LocalFsBlobStore};
use proptest::prelude::*;

proptest! {
    #[test]
    fn local_fs_rejects_traversal_and_absolute_keys(
        prefix in "[a-z0-9_-]{0,12}",
        suffix in "[a-z0-9_.-]{1,12}",
        abs_mode in proptest::bool::ANY,
    ) {
        let key = if abs_mode {
            format!("/{prefix}/{suffix}")
        } else if prefix.is_empty() {
            format!("../{suffix}")
        } else {
            format!("{prefix}/../{suffix}")
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        let res = rt.block_on(async {
            let store = LocalFsBlobStore::new(std::env::temp_dir().join("app-storage-prop-test"));
            store.put(&key, b"x".to_vec()).await
        });
        prop_assert!(matches!(res, Err(AppError::Validation(_))), "key={} res={:?}", key, res);
    }
}
