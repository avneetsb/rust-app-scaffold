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
use uuid::Uuid;

/// Maximum number of blob keys returned in a single `list()` call.
pub const MAX_LIST_KEYS: usize = 10_000;

fn validate_blob_key(key: &str) -> AppResult<PathBuf> {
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
    if clean.as_os_str().is_empty() {
        return Err(AppError::Validation("invalid blob key".to_string()));
    }
    Ok(clean)
}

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
        let clean = validate_blob_key(key)?;
        Ok(self.root.join(clean))
    }

    async fn canonical_checked(&self, key: &str, must_exist: bool) -> AppResult<PathBuf> {
        let path = self.safe_path(key)?;
        let root_canon = tokio::fs::canonicalize(&self.root)
            .await
            .unwrap_or_else(|_| self.root.clone());
        if must_exist {
            let meta = match tokio::fs::symlink_metadata(&path).await {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(path),
                Err(e) => return Err(AppError::Internal(format!("blob stat failed: {e}"))),
            };
            if meta.file_type().is_symlink() {
                return Err(AppError::Validation(
                    "symlink blob paths are forbidden".to_string(),
                ));
            }
            let target_canon = tokio::fs::canonicalize(&path)
                .await
                .map_err(|e| AppError::Internal(format!("blob canonicalize failed: {e}")))?;
            if !target_canon.starts_with(&root_canon) {
                return Err(AppError::Validation(
                    "blob path escapes storage root".to_string(),
                ));
            }
            return Ok(target_canon);
        }
        if let Some(parent) = path.parent()
            && tokio::fs::try_exists(parent).await.unwrap_or(false)
        {
            let parent_canon = tokio::fs::canonicalize(parent)
                .await
                .map_err(|e| AppError::Internal(format!("blob dir canonicalize failed: {e}")))?;
            if !parent_canon.starts_with(&root_canon) {
                return Err(AppError::Validation(
                    "blob directory escapes storage root".to_string(),
                ));
            }
        }
        Ok(path)
    }
}

#[async_trait]
impl BlobStore for LocalFsBlobStore {
    async fn put(&self, key: &str, data: Vec<u8>) -> AppResult<()> {
        tokio::fs::create_dir_all(&self.root)
            .await
            .map_err(|e| AppError::Internal(format!("blob root create failed: {e}")))?;
        let path = self.canonical_checked(key, false).await?;
        let parent = path
            .parent()
            .ok_or_else(|| AppError::Validation("invalid blob path".to_string()))?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::Internal(format!("blob dir create failed: {e}")))?;
        let tmp_name = format!(".tmp.{}", Uuid::now_v7());
        let tmp_path = parent.join(tmp_name);
        tokio::fs::write(&tmp_path, data)
            .await
            .map_err(|e| AppError::Internal(format!("blob write failed: {e}")))?;
        if let Err(err) = tokio::fs::rename(&tmp_path, &path).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(AppError::Internal(format!(
                "blob commit rename failed: {err}"
            )));
        }
        Ok(())
    }

    async fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
        let path = self.canonical_checked(key, true).await?;
        match tokio::fs::read(&path).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(AppError::Internal(format!("blob read failed: {err}"))),
        }
    }

    async fn delete(&self, key: &str) -> AppResult<bool> {
        let path = self.canonical_checked(key, true).await?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(AppError::Internal(format!("blob delete failed: {err}"))),
        }
    }

    async fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let start_dir = if let Some((dir_prefix, _)) = prefix.rsplit_once('/') {
            let candidate = self
                .safe_path(dir_prefix)
                .unwrap_or_else(|_| self.root.clone());
            if tokio::fs::try_exists(&candidate).await.unwrap_or(false) {
                candidate
            } else {
                return Ok(Vec::new());
            }
        } else {
            self.root.clone()
        };
        let mut out = Vec::new();
        let mut stack = vec![start_dir];
        while let Some(dir) = stack.pop() {
            if out.len() >= MAX_LIST_KEYS {
                break;
            }
            let mut rd = match tokio::fs::read_dir(&dir).await {
                Ok(rd) => rd,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => {
                    tracing::warn!(dir = %dir.display(), error = %err, "blob list read_dir failed");
                    continue;
                }
            };
            while let Ok(Some(entry)) = rd.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(".tmp.") {
                    continue;
                }
                let p = entry.path();
                let Ok(meta) = tokio::fs::symlink_metadata(&p).await else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    stack.push(p);
                } else if let Ok(rel) = p.strip_prefix(&self.root) {
                    let key = rel.to_string_lossy().replace('\\', "/");
                    if key.starts_with(prefix) {
                        out.push(key);
                        if out.len() >= MAX_LIST_KEYS {
                            break;
                        }
                    }
                }
            }
        }
        out.sort();
        Ok(out)
    }
}

/// Thread-safe in-memory [`BlobStore`] fake for unit tests (enforces key validation parity).
#[derive(Default, Clone)]
pub struct InMemoryBlobStore {
    files: Arc<RwLock<HashMap<String, Vec<u8>>>>,
}

#[async_trait]
impl BlobStore for InMemoryBlobStore {
    async fn put(&self, key: &str, data: Vec<u8>) -> AppResult<()> {
        validate_blob_key(key)?;
        self.files.write().await.insert(key.to_string(), data);
        Ok(())
    }

    async fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
        validate_blob_key(key)?;
        Ok(self.files.read().await.get(key).cloned())
    }

    async fn delete(&self, key: &str) -> AppResult<bool> {
        validate_blob_key(key)?;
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
        keys.truncate(MAX_LIST_KEYS);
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
