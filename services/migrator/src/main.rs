//! `migrator`: one-shot container running versioned SeaORM migrations against PostgreSQL.

use app_config::AppConfig;
use app_migrations::Migrator;
use app_pools::DbPool;
use sea_orm_migration::MigratorTrait;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = AppConfig::from_env()?;
    let service_name = if config.service_name == "app" {
        config.migrator_name.clone()
    } else {
        config.service_name.clone()
    };
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    let db = DbPool::connect(&config).await?;
    tracing::info!("applying database migrations");
    Migrator::up(db.conn(), None).await?;
    tracing::info!("database migrations completed");
    Ok(())
}
