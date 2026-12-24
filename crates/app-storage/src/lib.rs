//! Zero-container hexagonal blob/file storage port (`BlobStore`) with safe local-volume
//! adapter (`LocalFsBlobStore`) and in-memory test fake (`InMemoryBlobStore`).
//!
//! Swap to S3/RustFS later by adding a single adapter implementing [`BlobStore`].

use app_core::{AppError, AppResult};
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;

/// Hexagonal port for object/file storage.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Store bytes under a logical relative key (e.g. `uploads/report.pdf`).
    async fn put(&self, key: &str, data: Vec<u8>) -> AppResult<()>;
    /// Retrieve stored bytes by key.
    async fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>>;
    /// Delete a blob by key.
    async fn delete(&self, key: &str) -> AppResult<bool>;
    /// List keys starting with `prefix`.
    async fn list(&self, prefix: &str) -> AppResult<Vec<String>>;
}

/// Safe local-filesystem [`BlobStore`] backed by a Docker volume (zero extra container).
#[derive(Clone)]
pub struct LocalFsBlobStore {
    root: PathBuf,
}

impl LocalFsBlobStore {
    /// Create a blob store rooted at `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn safe_path(&self, key: &str) -> AppResult<PathBuf> {
        let rel = Path::new(key);
        if rel.is_absolute() || key.trim().is_empty() {
            return Err(AppError::Validation("invalid blob key".to_string()));
        }
        let mut clean = PathBuf::new();
        for comp in rel.components() {
            match comp {
                Component::Normal(p) => clean.push(p),
                _ => {
                    return Err(AppError::Validation(
                        "blob key must not contain path traversal segments".to_string(),
                    ));
                }
            }
        }
        Ok(self.root.join(clean))
    }
}

#[async_trait]
impl BlobStore for LocalFsBlobStore {
    async fn put(&self, key: &str, data: Vec<u8>) -> AppResult<()> {
        let path = self.safe_path(key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("blob dir create failed: {e}")))?;
        }
        tokio::fs::write(&path, data)
            .await
            .map_err(|e| AppError::Internal(format!("blob write failed: {e}")))?;
        Ok(())
    }

    async fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
        let path = self.safe_path(key)?;
        match tokio::fs::read(&path).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(AppError::Internal(format!("blob read failed: {err}"))),
        }
    }

    async fn delete(&self, key: &str) -> AppResult<bool> {
        let path = self.safe_path(key)?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(AppError::Internal(format!("blob delete failed: {err}"))),
        }
    }

    async fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let mut out = Vec::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(mut rd) = tokio::fs::read_dir(&dir).await else {
                continue;
            };
            while let Ok(Some(entry)) = rd.next_entry().await {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(rel) = p.strip_prefix(&self.root) {
                    let key = rel.to_string_lossy().replace('\\', "/");
                    if key.starts_with(prefix) {
                        out.push(key);
                    }
                }
            }
        }
        out.sort();
        Ok(out)
    }
}

/// Thread-safe in-memory [`BlobStore`] fake for unit tests.
#[derive(Default, Clone)]
pub struct InMemoryBlobStore {
    files: Arc<RwLock<HashMap<String, Vec<u8>>>>,
}

#[async_trait]
impl BlobStore for InMemoryBlobStore {
    async fn put(&self, key: &str, data: Vec<u8>) -> AppResult<()> {
        self.files.write().await.insert(key.to_string(), data);
        Ok(())
    }

    async fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
        Ok(self.files.read().await.get(key).cloned())
    }

    async fn delete(&self, key: &str) -> AppResult<bool> {
        Ok(self.files.write().await.remove(key).is_some())
    }

    async fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let mut keys: Vec<String> = self
            .files
            .read()
            .await
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        keys.sort();
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_path_traversal_and_round_trips_in_memory() {
        let fs_store = LocalFsBlobStore::new("/tmp/test-blobs");
        assert!(fs_store.safe_path("../etc/passwd").is_err());
        assert!(fs_store.safe_path("/abs/path").is_err());
        assert!(fs_store.safe_path("docs/a.txt").is_ok());

        let mem = InMemoryBlobStore::default();
        assert!(mem.put("notes/hello.txt", b"hi".to_vec()).await.is_ok());
        assert_eq!(
            mem.get("notes/hello.txt").await.ok().flatten(),
            Some(b"hi".to_vec())
        );
        assert_eq!(
            mem.list("notes/").await.ok(),
            Some(vec!["notes/hello.txt".to_string()])
        );
        assert_eq!(mem.delete("notes/hello.txt").await.ok(), Some(true));
    }
}
