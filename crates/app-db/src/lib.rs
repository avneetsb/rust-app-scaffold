//! SeaORM entities, OLTP repository helpers, pgvector search, and DuckDB/Parquet export helpers.

use app_core::{AppError, AppResult, PageRequest, PageResponse};
use app_pools::DbPool;
use chrono::{DateTime, Utc};
use sea_orm::{
    AccessMode, ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IsolationLevel,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// FACTORY_ANCHOR:db_modules
// FACTORY_ANCHOR:db_reexports

/// OLTP entity module for `items`.
pub mod item {
    use chrono::{DateTime, Utc};
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};
    use uuid::Uuid;

    /// Primary OLTP entity stored in `public.items`.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "items")]
    pub struct Model {
        /// Primary key (UUIDv7).
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        /// Human-readable item name.
        pub name: String,
        /// Optional description used for ML embedding generation.
        pub description: String,
        /// Free-form structured metadata.
        pub metadata: Json,
        /// Creation timestamp (UTC).
        pub created_at: DateTime<Utc>,
        /// Last update timestamp (UTC).
        pub updated_at: DateTime<Utc>,
    }

    /// Entity relations (placeholder for future child entities).
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// Time-series event row persisted via the batched [`app_pools::WritePool`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryRow {
    /// Time-ordered event identifier.
    pub id: Uuid,
    /// Metric or event name (e.g. `api.request`, `ml.inference`).
    pub event_name: String,
    /// Originating microservice name.
    pub service: String,
    /// Numeric measurement value for OLAP rollups.
    pub value: f64,
    /// Structured event tags.
    pub tags: serde_json::Value,
    /// UTC timestamp used for time-range partitioning.
    pub recorded_at: DateTime<Utc>,
}

/// Repository facade enforcing ORM access over the pooled [`DbPool`].
#[derive(Clone)]
pub struct ItemRepository {
    db: DbPool,
}

impl ItemRepository {
    /// Build a repository backed by the enforced [`DbPool`].
    #[must_use]
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }

    /// Insert a new OLTP item record.
    pub async fn create(
        &self,
        name: String,
        description: String,
        metadata: serde_json::Value,
    ) -> AppResult<item::Model> {
        let now = Utc::now();
        let active = item::ActiveModel {
            id: Set(Uuid::now_v7()),
            name: Set(name),
            description: Set(description),
            metadata: Set(metadata),
            created_at: Set(now),
            updated_at: Set(now),
        };
        active
            .insert(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("insert item failed: {e}")))
    }

    /// Retrieve an item by primary key.
    pub async fn find_by_id(&self, id: Uuid) -> AppResult<Option<item::Model>> {
        item::Entity::find_by_id(id)
            .one(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("find item failed: {e}")))
    }

    /// Return a bounded page of items ordered newest first.
    pub async fn list(&self, page: PageRequest) -> AppResult<PageResponse<item::Model>> {
        let (offset, limit) = page.validate()?;
        let total = item::Entity::find()
            .count(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("count items failed: {e}")))?;
        let items = item::Entity::find()
            .order_by_desc(item::Column::CreatedAt)
            .offset(offset)
            .limit(limit)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("list items failed: {e}")))?;
        Ok(PageResponse {
            items,
            page: page.page,
            per_page: page.per_page,
            total,
        })
    }

    /// Return a consistent snapshot of up to `max_rows` items ordered by primary key (keyset pagination).
    /// Returns `(rows, truncated)` inside a read-only `REPEATABLE READ` transaction to prevent offset drift.
    pub async fn list_for_export(&self, max_rows: u64) -> AppResult<(Vec<item::Model>, bool)> {
        const BATCH_SIZE: u64 = 500;
        let cap = max_rows.clamp(1, 100_000);
        let tx = self
            .db
            .conn()
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await
            .map_err(|e| AppError::Database(format!("begin export tx failed: {e}")))?;

        let mut out: Vec<item::Model> = Vec::new();
        let mut cursor: Option<Uuid> = None;
        let mut truncated = false;

        loop {
            let remaining = cap.saturating_sub(out.len() as u64);
            let fetch_limit = (remaining + 1).min(BATCH_SIZE);
            let mut query = item::Entity::find().order_by_asc(item::Column::Id);
            if let Some(last_id) = cursor {
                query = query.filter(item::Column::Id.gt(last_id));
            }
            let batch = query
                .limit(fetch_limit)
                .all(&tx)
                .await
                .map_err(|e| AppError::Database(format!("export items query failed: {e}")))?;
            if batch.is_empty() {
                break;
            }
            let batch_len = batch.len() as u64;
            for row in batch {
                if (out.len() as u64) >= cap {
                    truncated = true;
                    break;
                }
                cursor = Some(row.id);
                out.push(row);
            }
            if truncated || batch_len < fetch_limit {
                break;
            }
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Database(format!("commit export tx failed: {e}")))?;
        Ok((out, truncated))
    }

    /// Insert a new OLTP item record with an explicit ID using any connection/transaction.
    pub async fn create_with_id_and_conn<C: ConnectionTrait>(
        conn: &C,
        id: Uuid,
        name: String,
        description: String,
        metadata: serde_json::Value,
    ) -> AppResult<item::Model> {
        let now = Utc::now();
        let active = item::ActiveModel {
            id: Set(id),
            name: Set(name),
            description: Set(description),
            metadata: Set(metadata),
            created_at: Set(now),
            updated_at: Set(now),
        };
        active
            .insert(conn)
            .await
            .map_err(|e| AppError::Database(format!("insert item failed: {e}")))
    }

    /// Retrieve an item by primary key using any connection/transaction.
    pub async fn find_by_id_with_conn<C: ConnectionTrait>(
        conn: &C,
        id: Uuid,
    ) -> AppResult<Option<item::Model>> {
        item::Entity::find_by_id(id)
            .one(conn)
            .await
            .map_err(|e| AppError::Database(format!("find item failed: {e}")))
    }

    /// Delete an item by primary key using any connection/transaction.
    pub async fn delete_with_conn<C: ConnectionTrait>(conn: &C, id: Uuid) -> AppResult<bool> {
        let res = item::Entity::delete_many()
            .filter(item::Column::Id.eq(id))
            .exec(conn)
            .await
            .map_err(|e| AppError::Database(format!("delete item failed: {e}")))?;
        Ok(res.rows_affected > 0)
    }

    /// Update an existing item by primary key, returning `None` if absent (TOCTOU-safe).
    pub async fn update(
        &self,
        id: Uuid,
        name: String,
        description: String,
        metadata: serde_json::Value,
    ) -> AppResult<Option<item::Model>> {
        let tx = self
            .db
            .conn()
            .begin()
            .await
            .map_err(|e| AppError::Database(format!("begin update item tx failed: {e}")))?;
        let Some(existing) = item::Entity::find_by_id(id)
            .lock_exclusive()
            .one(&tx)
            .await
            .map_err(|e| AppError::Database(format!("lock item for update failed: {e}")))?
        else {
            return Ok(None);
        };
        let mut active: item::ActiveModel = existing.into();
        active.name = Set(name);
        active.description = Set(description);
        active.metadata = Set(metadata);
        active.updated_at = Set(Utc::now());
        let updated = active
            .update(&tx)
            .await
            .map_err(|e| AppError::Database(format!("update item failed: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| AppError::Database(format!("commit update item tx failed: {e}")))?;
        Ok(Some(updated))
    }

    /// Delete an item by primary key, returning whether a row was removed.
    pub async fn delete(&self, id: Uuid) -> AppResult<bool> {
        Self::delete_with_conn(self.db.conn(), id).await
    }

    /// Borrow the underlying [`DbPool`] for multi-step transactions.
    #[must_use]
    pub fn pool(&self) -> &DbPool {
        &self.db
    }
}

/// Insert a batch of time-series telemetry rows inside a single multi-row SQL insert.
pub async fn insert_telemetry_batch(db: &DbPool, rows: &[TelemetryRow]) -> AppResult<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    for row in rows {
        if !row.value.is_finite() {
            return Err(AppError::Validation(
                "telemetry row value must be finite".to_string(),
            ));
        }
    }
    let backend = db.conn().get_database_backend();
    let mut values: Vec<sea_orm::Value> = Vec::with_capacity(rows.len() * 6);
    let mut tuples = Vec::with_capacity(rows.len());
    for (idx, row) in rows.iter().enumerate() {
        let base = idx * 6;
        tuples.push(format!(
            "(${}, ${}, ${}, ${}, ${}, ${})",
            base + 1,
            base + 2,
            base + 3,
            base + 4,
            base + 5,
            base + 6
        ));
        values.push(row.id.into());
        values.push(row.event_name.clone().into());
        values.push(row.service.clone().into());
        values.push(row.value.into());
        values.push(row.tags.clone().into());
        values.push(row.recorded_at.into());
    }
    // ARCH_ALLOW_STATIC_SQL: dynamic positional placeholders ($1..$N) only; all row values are bound via SeaORM parameters
    let sql = format!(
        "INSERT INTO telemetry_events (id, event_name, service, value, tags, recorded_at) VALUES {} ON CONFLICT (id, recorded_at) DO NOTHING",
        tuples.join(", ")
    );
    let stmt = Statement::from_sql_and_values(backend, sql, values);
    let res = db
        .conn()
        .execute_raw(stmt)
        .await
        .map_err(|e| AppError::Database(format!("telemetry batch insert failed: {e}")))?;
    Ok(res.rows_affected())
}

/// Similarity search hit returned from `pgvector` HNSW cosine distance queries.
#[derive(Debug, Clone, Serialize, Deserialize, sea_orm::FromQueryResult)]
pub struct SimilarItemRow {
    /// Matching item UUID.
    pub item_id: Uuid,
    /// Model name associated with the stored embedding.
    pub model: String,
    /// Cosine similarity (`1.0 - cosine_distance`).
    pub similarity: f64,
}

/// Repository facade for `pgvector` embeddings stored in `public.item_embeddings`.
#[derive(Clone)]
pub struct ItemEmbeddingRepository {
    db: DbPool,
}

impl ItemEmbeddingRepository {
    /// Build a repository backed by [`DbPool`].
    #[must_use]
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }

    /// Insert or update an item's embedding vector.
    pub async fn upsert(&self, item_id: Uuid, model: &str, embedding: &[f32]) -> AppResult<()> {
        if embedding.is_empty() || embedding.iter().any(|v| !v.is_finite()) {
            return Err(AppError::Validation(
                "embedding vector must be non-empty and contain only finite floats".to_string(),
            ));
        }
        let lit = format_vector_literal(embedding);
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "INSERT INTO item_embeddings (item_id, model, embedding, created_at) VALUES ($1, $2, $3::vector, NOW()) ON CONFLICT (item_id) DO UPDATE SET model = EXCLUDED.model, embedding = EXCLUDED.embedding",
            [item_id.into(), model.to_string().into(), lit.into()],
        );
        self.db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("upsert embedding failed: {e}")))?;
        Ok(())
    }

    /// Find the top `limit` (bounded `1..=100`) most similar items by cosine distance (`<=>`).
    pub async fn search_similar(
        &self,
        model: &str,
        query_embedding: &[f32],
        limit: u64,
    ) -> AppResult<Vec<SimilarItemRow>> {
        if query_embedding.is_empty() || query_embedding.iter().any(|v| !v.is_finite()) {
            return Err(AppError::Validation(
                "query embedding must be non-empty and contain only finite floats".to_string(),
            ));
        }
        let lit = format_vector_literal(query_embedding);
        let bounded = i64::try_from(limit.clamp(1, 100)).unwrap_or(10);
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "SELECT item_id, model, (1.0 - (embedding <=> $1::vector))::double precision AS similarity FROM item_embeddings WHERE model = $2 ORDER BY embedding <=> $1::vector ASC LIMIT $3",
            [lit.into(), model.to_string().into(), bounded.into()],
        );
        <SimilarItemRow as sea_orm::FromQueryResult>::find_by_statement(stmt)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("vector similarity search failed: {e}")))
    }
}

/// Format a float vector as a pgvector literal string (e.g. `[0.1,0.2]`).
#[must_use]
pub fn format_vector_literal(vec: &[f32]) -> String {
    let mut out = String::with_capacity(vec.len() * 8 + 2);
    out.push('[');
    for (idx, val) in vec.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!("{val:.6}"));
    }
    out.push(']');
    out
}

/// Allowed export table names to prevent SQL injection in export helpers.
#[derive(Debug, Clone, Copy)]
pub enum ExportTable {
    /// OLTP items table.
    Items,
    /// Time-series telemetry table.
    TelemetryEvents,
    /// OLAP hourly summary materialized view.
    TelemetryHourlySummary,
}

impl ExportTable {
    /// Return the static SQL identifier for the table/view.
    #[must_use]
    pub const fn as_sql_ident(self) -> &'static str {
        match self {
            Self::Items => "public.items",
            Self::TelemetryEvents => "public.telemetry_events",
            Self::TelemetryHourlySummary => "public.telemetry_hourly_summary",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_pgvector_literal() {
        assert_eq!(
            format_vector_literal(&[0.5, -1.0, 0.25]),
            "[0.500000,-1.000000,0.250000]"
        );
    }

    #[test]
    fn export_table_names_are_allowlisted() {
        assert_eq!(ExportTable::Items.as_sql_ident(), "public.items");
        assert_eq!(
            ExportTable::TelemetryEvents.as_sql_ident(),
            "public.telemetry_events"
        );
    }
}
