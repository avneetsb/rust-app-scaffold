use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE IF NOT EXISTS audit_logs (
                    id UUID PRIMARY KEY,
                    actor VARCHAR(128) NOT NULL,
                    action VARCHAR(128) NOT NULL,
                    entity_type VARCHAR(128) NOT NULL,
                    entity_id VARCHAR(128) NOT NULL,
                    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                );

                CREATE INDEX IF NOT EXISTS idx_audit_logs_created
                    ON audit_logs (created_at DESC);

                CREATE INDEX IF NOT EXISTS idx_audit_logs_entity
                    ON audit_logs (entity_type, entity_id);

                CREATE TABLE IF NOT EXISTS trash_bin (
                    id UUID PRIMARY KEY,
                    entity_type VARCHAR(128) NOT NULL,
                    entity_id VARCHAR(128) NOT NULL,
                    actor VARCHAR(128) NOT NULL,
                    snapshot JSONB NOT NULL,
                    deleted_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    restored_at TIMESTAMPTZ,
                    expires_at TIMESTAMPTZ NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_trash_bin_active
                    ON trash_bin (restored_at, deleted_at DESC);
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DROP TABLE IF EXISTS trash_bin;
                DROP TABLE IF EXISTS audit_logs;
                "#,
            )
            .await?;
        Ok(())
    }
}
