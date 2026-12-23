use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Uses pgvector when extension is installed; falls back cleanly to REAL[] on plain PG.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DO $$
                BEGIN
                    IF EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'vector') THEN
                        CREATE EXTENSION IF NOT EXISTS vector;
                        CREATE TABLE IF NOT EXISTS item_embeddings (
                            item_id UUID PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
                            model VARCHAR(128) NOT NULL,
                            embedding vector(16) NOT NULL,
                            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                        );
                        CREATE INDEX IF NOT EXISTS idx_item_embeddings_hnsw
                            ON item_embeddings USING hnsw (embedding vector_cosine_ops);
                    ELSE
                        CREATE TABLE IF NOT EXISTS item_embeddings (
                            item_id UUID PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
                            model VARCHAR(128) NOT NULL,
                            embedding REAL[] NOT NULL,
                            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                        );
                    END IF;
                END $$;
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS item_embeddings;")
            .await?;
        Ok(())
    }
}
