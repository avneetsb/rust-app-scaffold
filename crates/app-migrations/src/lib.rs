//! SeaORM database migrations covering OLTP, time-series, vector embeddings, and OLAP views.

use sea_orm_migration::prelude::*;

mod m0001_create_items;
mod m0002_create_telemetry_timeseries;
mod m0003_create_embeddings_vector;
mod m0004_create_olap_views;
mod m0005_create_jobs_tables;
mod m0006_create_audit_logs;
// FACTORY_ANCHOR:migration_mods

/// Root workspace migrator executed by the `migrator` microservice container.
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m0001_create_items::Migration),
            Box::new(m0002_create_telemetry_timeseries::Migration),
            Box::new(m0003_create_embeddings_vector::Migration),
            Box::new(m0004_create_olap_views::Migration),
            Box::new(m0005_create_jobs_tables::Migration),
            Box::new(m0006_create_audit_logs::Migration),
            // FACTORY_ANCHOR:migration_list
        ]
    }
}
