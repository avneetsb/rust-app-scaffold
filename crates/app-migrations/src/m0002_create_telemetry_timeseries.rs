use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Declarative range partitioning by month gives fast time-series ingestion,
        // efficient chunk pruning, and easy archival exports using pure PostgreSQL OSS.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE IF NOT EXISTS telemetry_events (
                    id UUID NOT NULL,
                    event_name VARCHAR(255) NOT NULL,
                    service VARCHAR(128) NOT NULL,
                    value DOUBLE PRECISION NOT NULL,
                    tags JSONB NOT NULL DEFAULT '{}'::jsonb,
                    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    PRIMARY KEY (id, recorded_at)
                ) PARTITION BY RANGE (recorded_at);

                CREATE TABLE IF NOT EXISTS telemetry_events_default
                    PARTITION OF telemetry_events DEFAULT;

                CREATE INDEX IF NOT EXISTS idx_telemetry_events_brin_time
                    ON telemetry_events USING BRIN (recorded_at);
                CREATE INDEX IF NOT EXISTS idx_telemetry_events_name_time
                    ON telemetry_events (event_name, recorded_at DESC);
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS telemetry_events;")
            .await?;
        Ok(())
    }
}
