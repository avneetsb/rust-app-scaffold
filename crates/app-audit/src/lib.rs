//! Immutable audit log and soft-delete trash bin port (`AuditStore`) with SeaORM PostgreSQL
//! (`SeaOrmAuditStore`) and deterministic in-memory (`InMemoryAuditStore`) adapters.

use app_core::{AppError, AppResult};
use app_pools::DbPool;
use app_pools::sea_orm::{ConnectionTrait, QueryResult, Statement, Value};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;

/// Append-only audit log record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Unique event ID (UUIDv7).
    pub id: Uuid,
    /// Authenticated actor (username or service).
    pub actor: String,
    /// Dotted action identifier (e.g. `item.created`, `item.deleted`).
    pub action: String,
    /// Domain entity type (e.g. `item`).
    pub entity_type: String,
    /// Target entity identifier as text.
    pub entity_id: String,
    /// Structured event metadata.
    pub payload: serde_json::Value,
    /// Creation timestamp (UTC).
    pub created_at: DateTime<Utc>,
}

/// Input payload to append an [`AuditEntry`].
#[derive(Debug, Clone)]
pub struct NewAuditEntry {
    /// Actor performing the action.
    pub actor: String,
    /// Action verb.
    pub action: String,
    /// Entity type.
    pub entity_type: String,
    /// Entity identifier.
    pub entity_id: String,
    /// Optional structured JSON details.
    pub payload: serde_json::Value,
}

/// Soft-deleted entity snapshot stored in the reversible trash bin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashRecord {
    /// Trash entry ID (UUIDv7).
    pub id: Uuid,
    /// Deleted entity type.
    pub entity_type: String,
    /// Deleted entity identifier.
    pub entity_id: String,
    /// Actor who deleted the record.
    pub actor: String,
    /// Full JSON snapshot used to restore the record.
    pub snapshot: serde_json::Value,
    /// Deletion timestamp (UTC).
    pub deleted_at: DateTime<Utc>,
    /// Restoration timestamp once restored.
    pub restored_at: Option<DateTime<Utc>>,
    /// Expiration timestamp after which the entry can be purged.
    pub expires_at: DateTime<Utc>,
}

/// Input payload to store a soft-deleted snapshot in the trash bin.
#[derive(Debug, Clone)]
pub struct NewTrashEntry {
    /// Deleted entity type.
    pub entity_type: String,
    /// Deleted entity identifier.
    pub entity_id: String,
    /// Actor who performed the delete.
    pub actor: String,
    /// Full JSON snapshot of the deleted record.
    pub snapshot: serde_json::Value,
    /// Retention duration in days (minimum 1).
    pub retention_days: i64,
}

/// Hexagonal port for immutable audit logging and reversible soft-delete trash storage.
#[async_trait]
pub trait AuditStore: Send + Sync {
    /// Append an immutable audit event.
    async fn append_audit(&self, entry: NewAuditEntry) -> AppResult<AuditEntry>;
    /// List recent audit events, optionally filtered by `entity_type`.
    async fn list_audit(&self, limit: u64, entity_type: Option<&str>)
    -> AppResult<Vec<AuditEntry>>;
    /// Store a deleted record snapshot inside the trash bin.
    async fn move_to_trash(&self, entry: NewTrashEntry) -> AppResult<TrashRecord>;
    /// List trash bin entries.
    async fn list_trash(&self, limit: u64, include_restored: bool) -> AppResult<Vec<TrashRecord>>;
    /// Mark a trash entry restored and return it (`None` if missing or already restored).
    async fn restore_from_trash(&self, trash_id: Uuid) -> AppResult<Option<TrashRecord>>;
    /// Delete expired un-restored entries from the trash bin.
    async fn purge_expired_trash(&self) -> AppResult<u64>;
}

fn map_audit_row(row: &QueryResult) -> AppResult<AuditEntry> {
    Ok(AuditEntry {
        id: row
            .try_get("", "id")
            .map_err(|e| AppError::Database(e.to_string()))?,
        actor: row
            .try_get("", "actor")
            .map_err(|e| AppError::Database(e.to_string()))?,
        action: row
            .try_get("", "action")
            .map_err(|e| AppError::Database(e.to_string()))?,
        entity_type: row
            .try_get("", "entity_type")
            .map_err(|e| AppError::Database(e.to_string()))?,
        entity_id: row
            .try_get("", "entity_id")
            .map_err(|e| AppError::Database(e.to_string()))?,
        payload: row
            .try_get("", "payload")
            .map_err(|e| AppError::Database(e.to_string()))?,
        created_at: row
            .try_get("", "created_at")
            .map_err(|e| AppError::Database(e.to_string()))?,
    })
}

fn map_trash_row(row: &QueryResult) -> AppResult<TrashRecord> {
    Ok(TrashRecord {
        id: row
            .try_get("", "id")
            .map_err(|e| AppError::Database(e.to_string()))?,
        entity_type: row
            .try_get("", "entity_type")
            .map_err(|e| AppError::Database(e.to_string()))?,
        entity_id: row
            .try_get("", "entity_id")
            .map_err(|e| AppError::Database(e.to_string()))?,
        actor: row
            .try_get("", "actor")
            .map_err(|e| AppError::Database(e.to_string()))?,
        snapshot: row
            .try_get("", "snapshot")
            .map_err(|e| AppError::Database(e.to_string()))?,
        deleted_at: row
            .try_get("", "deleted_at")
            .map_err(|e| AppError::Database(e.to_string()))?,
        restored_at: row
            .try_get("", "restored_at")
            .map_err(|e| AppError::Database(e.to_string()))?,
        expires_at: row
            .try_get("", "expires_at")
            .map_err(|e| AppError::Database(e.to_string()))?,
    })
}

/// PostgreSQL adapter implementing [`AuditStore`] strictly over [`DbPool`].
#[derive(Clone)]
pub struct SeaOrmAuditStore {
    db: DbPool,
}

impl SeaOrmAuditStore {
    /// Construct a PostgreSQL audit & trash store backed by `db`.
    #[must_use]
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }

    /// Append an audit entry inside an existing SeaORM connection or transaction.
    pub async fn append_audit_with_conn<C: ConnectionTrait>(
        conn: &C,
        entry: NewAuditEntry,
    ) -> AppResult<AuditEntry> {
        let id = Uuid::now_v7();
        let now = Utc::now();
        let backend = conn.get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "INSERT INTO audit_logs (id, actor, action, entity_type, entity_id, payload, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            vec![
                Value::from(id),
                Value::from(entry.actor.clone()),
                Value::from(entry.action.clone()),
                Value::from(entry.entity_type.clone()),
                Value::from(entry.entity_id.clone()),
                Value::from(entry.payload.clone()),
                Value::from(now),
            ],
        );
        conn.execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("append audit log failed: {e}")))?;
        Ok(AuditEntry {
            id,
            actor: entry.actor,
            action: entry.action,
            entity_type: entry.entity_type,
            entity_id: entry.entity_id,
            payload: entry.payload,
            created_at: now,
        })
    }

    /// Move a record snapshot to the trash bin inside an existing connection or transaction.
    pub async fn move_to_trash_with_conn<C: ConnectionTrait>(
        conn: &C,
        entry: NewTrashEntry,
    ) -> AppResult<TrashRecord> {
        let id = Uuid::now_v7();
        let now = Utc::now();
        let expires_at = now + Duration::days(entry.retention_days.max(1));
        let backend = conn.get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "INSERT INTO trash_bin (id, entity_type, entity_id, actor, snapshot, deleted_at, restored_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, NULL, $7)",
            vec![
                Value::from(id),
                Value::from(entry.entity_type.clone()),
                Value::from(entry.entity_id.clone()),
                Value::from(entry.actor.clone()),
                Value::from(entry.snapshot.clone()),
                Value::from(now),
                Value::from(expires_at),
            ],
        );
        conn.execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("move to trash failed: {e}")))?;
        Ok(TrashRecord {
            id,
            entity_type: entry.entity_type,
            entity_id: entry.entity_id,
            actor: entry.actor,
            snapshot: entry.snapshot,
            deleted_at: now,
            restored_at: None,
            expires_at,
        })
    }

    /// Mark an unexpired, un-restored trash entry restored inside an existing transaction.
    pub async fn restore_from_trash_with_conn<C: ConnectionTrait>(
        conn: &C,
        trash_id: Uuid,
    ) -> AppResult<Option<TrashRecord>> {
        let now = Utc::now();
        let backend = conn.get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "UPDATE trash_bin SET restored_at = $1 \
             WHERE id = $2 AND restored_at IS NULL AND expires_at > $1 \
             RETURNING id, entity_type, entity_id, actor, snapshot, deleted_at, restored_at, expires_at",
            vec![Value::from(now), Value::from(trash_id)],
        );
        let row = conn
            .query_one_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("restore trash failed: {e}")))?;
        match row {
            Some(r) => Ok(Some(map_trash_row(&r)?)),
            None => Ok(None),
        }
    }
}

#[async_trait]
impl AuditStore for SeaOrmAuditStore {
    async fn append_audit(&self, entry: NewAuditEntry) -> AppResult<AuditEntry> {
        Self::append_audit_with_conn(self.db.conn(), entry).await
    }

    async fn list_audit(
        &self,
        limit: u64,
        entity_type: Option<&str>,
    ) -> AppResult<Vec<AuditEntry>> {
        let bounded = i64::try_from(limit.clamp(1, 500)).unwrap_or(100);
        let backend = self.db.conn().get_database_backend();
        let stmt = match entity_type {
            Some(et) => Statement::from_sql_and_values(
                backend,
                "SELECT id, actor, action, entity_type, entity_id, payload, created_at \
                 FROM audit_logs WHERE entity_type = $1 ORDER BY created_at DESC LIMIT $2",
                vec![Value::from(et.to_string()), Value::from(bounded)],
            ),
            None => Statement::from_sql_and_values(
                backend,
                "SELECT id, actor, action, entity_type, entity_id, payload, created_at \
                 FROM audit_logs ORDER BY created_at DESC LIMIT $1",
                vec![Value::from(bounded)],
            ),
        };
        let rows = self
            .db
            .conn()
            .query_all_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("list audit logs failed: {e}")))?;
        rows.iter().map(map_audit_row).collect()
    }

    async fn move_to_trash(&self, entry: NewTrashEntry) -> AppResult<TrashRecord> {
        Self::move_to_trash_with_conn(self.db.conn(), entry).await
    }

    async fn list_trash(&self, limit: u64, include_restored: bool) -> AppResult<Vec<TrashRecord>> {
        let bounded = i64::try_from(limit.clamp(1, 500)).unwrap_or(100);
        let backend = self.db.conn().get_database_backend();
        let sql = if include_restored {
            "SELECT id, entity_type, entity_id, actor, snapshot, deleted_at, restored_at, expires_at \
             FROM trash_bin ORDER BY deleted_at DESC LIMIT $1"
        } else {
            "SELECT id, entity_type, entity_id, actor, snapshot, deleted_at, restored_at, expires_at \
             FROM trash_bin WHERE restored_at IS NULL ORDER BY deleted_at DESC LIMIT $1"
        };
        let stmt = Statement::from_sql_and_values(backend, sql, vec![Value::from(bounded)]);
        let rows = self
            .db
            .conn()
            .query_all_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("list trash failed: {e}")))?;
        rows.iter().map(map_trash_row).collect()
    }

    async fn restore_from_trash(&self, trash_id: Uuid) -> AppResult<Option<TrashRecord>> {
        Self::restore_from_trash_with_conn(self.db.conn(), trash_id).await
    }

    async fn purge_expired_trash(&self) -> AppResult<u64> {
        let now = Utc::now();
        let restored_cutoff = now - Duration::days(30);
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "DELETE FROM trash_bin \
             WHERE (restored_at IS NULL AND expires_at < $1) \
                OR (restored_at IS NOT NULL AND restored_at < $2)",
            vec![Value::from(now), Value::from(restored_cutoff)],
        );
        let res = self
            .db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("purge trash failed: {e}")))?;
        Ok(res.rows_affected())
    }
}

/// Deterministic in-memory fake implementing [`AuditStore`] for unit tests.
#[derive(Default, Clone)]
pub struct InMemoryAuditStore {
    audits: Arc<Mutex<Vec<AuditEntry>>>,
    trash: Arc<Mutex<Vec<TrashRecord>>>,
}

#[async_trait]
impl AuditStore for InMemoryAuditStore {
    async fn append_audit(&self, entry: NewAuditEntry) -> AppResult<AuditEntry> {
        let rec = AuditEntry {
            id: Uuid::now_v7(),
            actor: entry.actor,
            action: entry.action,
            entity_type: entry.entity_type,
            entity_id: entry.entity_id,
            payload: entry.payload,
            created_at: Utc::now(),
        };
        self.audits.lock().await.insert(0, rec.clone());
        Ok(rec)
    }

    async fn list_audit(
        &self,
        limit: u64,
        entity_type: Option<&str>,
    ) -> AppResult<Vec<AuditEntry>> {
        let max = usize::try_from(limit.clamp(1, 500)).unwrap_or(100);
        let guard = self.audits.lock().await;
        Ok(guard
            .iter()
            .filter(|a| entity_type.is_none_or(|et| a.entity_type == et))
            .take(max)
            .cloned()
            .collect())
    }

    async fn move_to_trash(&self, entry: NewTrashEntry) -> AppResult<TrashRecord> {
        let now = Utc::now();
        let rec = TrashRecord {
            id: Uuid::now_v7(),
            entity_type: entry.entity_type,
            entity_id: entry.entity_id,
            actor: entry.actor,
            snapshot: entry.snapshot,
            deleted_at: now,
            restored_at: None,
            expires_at: now + Duration::days(entry.retention_days),
        };
        self.trash.lock().await.insert(0, rec.clone());
        Ok(rec)
    }

    async fn list_trash(&self, limit: u64, include_restored: bool) -> AppResult<Vec<TrashRecord>> {
        let max = usize::try_from(limit.clamp(1, 500)).unwrap_or(100);
        let guard = self.trash.lock().await;
        Ok(guard
            .iter()
            .filter(|t| include_restored || t.restored_at.is_none())
            .take(max)
            .cloned()
            .collect())
    }

    async fn restore_from_trash(&self, trash_id: Uuid) -> AppResult<Option<TrashRecord>> {
        let now = Utc::now();
        let mut guard = self.trash.lock().await;
        let Some(rec) = guard
            .iter_mut()
            .find(|t| t.id == trash_id && t.restored_at.is_none() && t.expires_at > now)
        else {
            return Ok(None);
        };
        rec.restored_at = Some(now);
        Ok(Some(rec.clone()))
    }

    async fn purge_expired_trash(&self) -> AppResult<u64> {
        let now = Utc::now();
        let mut guard = self.trash.lock().await;
        let before = guard.len();
        guard.retain(|t| t.restored_at.is_some() || t.expires_at >= now);
        Ok((before - guard.len()) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_audit_and_trash_round_trip() {
        let store = InMemoryAuditStore::default();
        store
            .append_audit(NewAuditEntry {
                actor: "owner".into(),
                action: "item.created".into(),
                entity_type: "item".into(),
                entity_id: "i-1".into(),
                payload: serde_json::json!({ "name": "test" }),
            })
            .await
            .expect("append ok");
        store
            .append_audit(NewAuditEntry {
                actor: "owner".into(),
                action: "job.created".into(),
                entity_type: "job".into(),
                entity_id: "j-1".into(),
                payload: serde_json::json!({}),
            })
            .await
            .expect("append ok");

        let only_items = store.list_audit(10, Some("item")).await.expect("list ok");
        assert_eq!(only_items.len(), 1);
        assert_eq!(only_items[0].action, "item.created");

        let trashed = store
            .move_to_trash(NewTrashEntry {
                entity_type: "item".into(),
                entity_id: "i-1".into(),
                actor: "owner".into(),
                snapshot: serde_json::json!({ "name": "test" }),
                retention_days: 30,
            })
            .await
            .expect("trash ok");
        assert_eq!(store.list_trash(10, false).await.expect("list").len(), 1);

        let restored = store
            .restore_from_trash(trashed.id)
            .await
            .expect("restore ok");
        assert!(restored.is_some());
        assert!(
            store
                .restore_from_trash(trashed.id)
                .await
                .expect("second restore")
                .is_none()
        );
        assert_eq!(store.list_trash(10, false).await.expect("list").len(), 0);
        assert_eq!(store.list_trash(10, true).await.expect("list all").len(), 1);

        store
            .move_to_trash(NewTrashEntry {
                entity_type: "item".into(),
                entity_id: "expired".into(),
                actor: "owner".into(),
                snapshot: serde_json::json!({}),
                retention_days: -1,
            })
            .await
            .expect("expired trash");
        assert_eq!(store.purge_expired_trash().await.expect("purge"), 1);
    }
}
