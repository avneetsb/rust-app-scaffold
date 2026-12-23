use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Pre-aggregated OLAP view for fast dashboards & Parquet/CSV exports.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE MATERIALIZED VIEW IF NOT EXISTS telemetry_hourly_summary AS
                SELECT
                    date_trunc('hour', recorded_at) AS bucket,
                    service,
                    event_name,
                    COUNT(*) AS event_count,
                    AVG(value) AS avg_value,
                    MIN(value) AS min_value,
                    MAX(value) AS max_value
                FROM telemetry_events
                GROUP BY 1, 2, 3;

                CREATE UNIQUE INDEX IF NOT EXISTS idx_telemetry_hourly_summary_pk
                    ON telemetry_hourly_summary (bucket, service, event_name);
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP MATERIALIZED VIEW IF EXISTS telemetry_hourly_summary;")
            .await?;
        Ok(())
    }
}
