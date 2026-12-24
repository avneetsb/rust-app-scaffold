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
                CREATE TABLE IF NOT EXISTS background_jobs (
                    id UUID PRIMARY KEY,
                    name VARCHAR(255) NOT NULL,
                    kind VARCHAR(128) NOT NULL,
                    status VARCHAR(32) NOT NULL DEFAULT 'pending',
                    schedule_type VARCHAR(32) NOT NULL DEFAULT 'once',
                    cron_expr VARCHAR(128),
                    interval_secs BIGINT,
                    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
                    progress_pct SMALLINT NOT NULL DEFAULT 0,
                    progress_message TEXT NOT NULL DEFAULT '',
                    attempts INTEGER NOT NULL DEFAULT 0,
                    max_attempts INTEGER NOT NULL DEFAULT 3,
                    cancel_requested BOOLEAN NOT NULL DEFAULT FALSE,
                    last_error TEXT,
                    next_run_at TIMESTAMPTZ,
                    last_run_at TIMESTAMPTZ,
                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                );

                CREATE INDEX IF NOT EXISTS idx_background_jobs_due
                    ON background_jobs (status, next_run_at);

                CREATE TABLE IF NOT EXISTS job_runs (
                    id UUID PRIMARY KEY,
                    job_id UUID NOT NULL REFERENCES background_jobs(id) ON DELETE CASCADE,
                    status VARCHAR(32) NOT NULL,
                    attempt INTEGER NOT NULL,
                    output JSONB NOT NULL DEFAULT '{}'::jsonb,
                    error_message TEXT,
                    started_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    finished_at TIMESTAMPTZ
                );

                CREATE INDEX IF NOT EXISTS idx_job_runs_job_started
                    ON job_runs (job_id, started_at DESC);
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
                DROP TABLE IF EXISTS job_runs;
                DROP TABLE IF EXISTS background_jobs;
                "#,
            )
            .await?;
        Ok(())
    }
}
