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

                -- Pre-create current + next 2 monthly partitions immediately so first-day
                -- telemetry never lands in telemetry_events_default (which blocks attaching
                -- the current month's partition later).
                DO $$
                DECLARE
                    m INTEGER;
                    part_start TIMESTAMPTZ;
                    part_end TIMESTAMPTZ;
                    part_name TEXT;
                BEGIN
                    FOR m IN 0..2 LOOP
                        part_start := date_trunc('month', NOW()) + make_interval(months => m);
                        part_end := part_start + INTERVAL '1 month';
                        part_name := format('telemetry_events_%s', to_char(part_start AT TIME ZONE 'UTC', 'YYYY_MM'));
                        EXECUTE format(
                            'CREATE TABLE IF NOT EXISTS %I PARTITION OF telemetry_events FOR VALUES FROM (%L) TO (%L)',
                            part_name, part_start, part_end
                        );
                    END LOOP;
                END $$;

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
