//! SeaORM entities, OLTP repository helpers, pgvector search, and DuckDB/Parquet export helpers.

use app_core::{AppError, AppResult, PageRequest, PageResponse};
use app_pools::DbPool;
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, Statement, TransactionTrait,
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

    /// Update an existing item by primary key, returning `None` if absent.
    pub async fn update(
        &self,
        id: Uuid,
        name: String,
        description: String,
        metadata: serde_json::Value,
    ) -> AppResult<Option<item::Model>> {
        let Some(existing) = self.find_by_id(id).await? else {
            return Ok(None);
        };
        let mut active: item::ActiveModel = existing.into();
        active.name = Set(name);
        active.description = Set(description);
        active.metadata = Set(metadata);
        active.updated_at = Set(Utc::now());
        active
            .update(self.db.conn())
            .await
            .map(Some)
            .map_err(|e| AppError::Database(format!("update item failed: {e}")))
    }

    /// Delete an item by primary key, returning whether a row was removed.
    pub async fn delete(&self, id: Uuid) -> AppResult<bool> {
        let res = item::Entity::delete_many()
            .filter(item::Column::Id.eq(id))
            .exec(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("delete item failed: {e}")))?;
        Ok(res.rows_affected > 0)
    }
}

/// Insert a batch of time-series telemetry rows inside a single atomic DB transaction.
pub async fn insert_telemetry_batch(db: &DbPool, rows: &[TelemetryRow]) -> AppResult<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    let backend = db.conn().get_database_backend();
    let tx = db
        .conn()
        .begin()
        .await
        .map_err(|e| AppError::Database(format!("begin telemetry tx failed: {e}")))?;
    let mut inserted = 0_u64;
    for row in rows {
        let stmt = Statement::from_sql_and_values(
            backend,
            "INSERT INTO telemetry_events (id, event_name, service, value, tags, recorded_at) VALUES ($1, $2, $3, $4, $5, $6)",
            [
                row.id.into(),
                row.event_name.clone().into(),
                row.service.clone().into(),
                row.value.into(),
                row.tags.clone().into(),
                row.recorded_at.into(),
            ],
        );
        tx.execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("telemetry insert failed: {e}")))?;
        inserted += 1;
    }
    tx.commit()
        .await
        .map_err(|e| AppError::Database(format!("commit telemetry tx failed: {e}")))?;
    Ok(inserted)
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
