//! `event-worker`: NATS JetStream consumer with post-commit batched [`WritePool`] persistence,
//! DLQ routing with owner alerts, and the production [`JobEngine`] background/cron scheduler.

use app_audit::{AuditStore, SeaOrmAuditStore};
use app_config::AppConfig;
use app_core::{AppError, AppResult};
use app_db::{TelemetryRow, insert_telemetry_batch};
use app_events::{EventEnvelope, EventPublisher, JetStreamPublisher, subjects};
use app_http::render_metrics;
use app_jobs::{
    JobContext, JobEngine, JobHandler, JobRegistry, JobSchedule, JobSpec, SeaOrmJobStore,
};
use app_notify::{Notification, NotifySeverity, build_notifier};
use app_pools::{AsyncTaskPool, DbPool, HttpClientPool, QueuePool, WritePool};
use app_secrets::{OpenBaoClient, hydrate_config_secrets};
use async_trait::async_trait;
use axum::{Router, routing::get};
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, Utc};
use futures::StreamExt;
use sea_orm::{ConnectionTrait, Statement};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

struct PendingEvent {
    row: TelemetryRow,
    msg: app_pools::async_nats::jetstream::Message,
}

fn parse_partition_year_month(name: &str) -> Option<(i32, u32)> {
    let suffix = name.strip_prefix("telemetry_events_")?;
    let (y_str, m_str) = suffix.split_once('_')?;
    if y_str.len() != 4 || m_str.len() != 2 {
        return None;
    }
    let year: i32 = y_str.parse().ok()?;
    let month: u32 = m_str.parse().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

fn expired_partition_names(names: &[String], today: NaiveDate, retention_days: u32) -> Vec<String> {
    let cutoff = today - ChronoDuration::days(i64::from(retention_days.max(30)));
    let mut expired = Vec::new();
    for name in names {
        let Some((year, month)) = parse_partition_year_month(name) else {
            continue;
        };
        let next_total = (year * 12) + (month as i32 - 1) + 1;
        let next_year = next_total.div_euclid(12);
        let next_month = (next_total.rem_euclid(12) + 1) as u32;
        if let Some(month_end_exclusive) = NaiveDate::from_ymd_opt(next_year, next_month, 1)
            && month_end_exclusive <= cutoff
        {
            expired.push(format!("telemetry_events_{year:04}_{month:02}"));
        }
    }
    expired
}

/// Ensures current + next 2 monthly partitions exist and prunes expired partitions.
struct EnsurePartitionsHandler {
    db: DbPool,
    retention_days: u32,
}

#[async_trait]
impl JobHandler for EnsurePartitionsHandler {
    fn kind(&self) -> &str {
        "sys.ensure_partitions"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        _payload: serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        let now = Utc::now().date_naive();
        let backend = self.db.conn().get_database_backend();
        let mut ensured = Vec::new();
        for offset in 0..=2_u32 {
            let total_months = (now.year() * 12) + (now.month() as i32 - 1) + offset as i32;
            let year = total_months.div_euclid(12);
            let month = (total_months.rem_euclid(12) + 1) as u32;
            let next_total = total_months + 1;
            let next_year = next_total.div_euclid(12);
            let next_month = (next_total.rem_euclid(12) + 1) as u32;

            let Some(start) = NaiveDate::from_ymd_opt(year, month, 1) else {
                continue;
            };
            let Some(end) = NaiveDate::from_ymd_opt(next_year, next_month, 1) else {
                continue;
            };
            let part_name = format!("telemetry_events_{year:04}_{month:02}");
            let sql = format!(
                "CREATE TABLE IF NOT EXISTS {part_name} PARTITION OF telemetry_events FOR VALUES FROM ('{start}') TO ('{end}')"
            );
            self.db
                .conn()
                .execute_raw(Statement::from_string(backend, sql))
                .await
                .map_err(|e| AppError::Database(format!("partition {part_name} failed: {e}")))?;
            ensured.push(part_name);
        }

        let mut pruned = Vec::new();
        if let Ok(rows) = self
            .db
            .conn()
            .query_all_raw(Statement::from_string(
                backend,
                "SELECT c.relname FROM pg_inherits i \
                 JOIN pg_class c ON c.oid = i.inhrelid \
                 JOIN pg_class p ON p.oid = i.inhparent \
                 WHERE p.relname = 'telemetry_events'"
                    .to_string(),
            ))
            .await
        {
            let existing: Vec<String> = rows
                .iter()
                .filter_map(|r| r.try_get::<String>("", "relname").ok())
                .collect();
            for part_name in expired_partition_names(&existing, now, self.retention_days) {
                let drop_sql = format!("DROP TABLE IF EXISTS public.{part_name}");
                if self
                    .db
                    .conn()
                    .execute_raw(Statement::from_string(backend, drop_sql))
                    .await
                    .is_ok()
                {
                    pruned.push(part_name);
                }
            }
        }

        ctx.report_progress(100, "monthly partitions ensured and pruned")
            .await?;
        Ok(serde_json::json!({ "partitions": ensured, "pruned": pruned }))
    }
}

/// Daily cleanup job removing expired un-restored rows from `trash_bin`.
struct PurgeExpiredTrashHandler {
    db: DbPool,
}

#[async_trait]
impl JobHandler for PurgeExpiredTrashHandler {
    fn kind(&self) -> &str {
        "sys.purge_expired_trash"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        _payload: serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        let store = SeaOrmAuditStore::new(self.db.clone());
        let purged = store.purge_expired_trash().await?;
        ctx.report_progress(100, "expired trash purged").await?;
        Ok(serde_json::json!({ "purged": purged }))
    }
}

/// Refreshes the hourly OLAP materialized view (`telemetry_hourly_summary`).
struct RefreshOlapViewsHandler {
    db: DbPool,
}

#[async_trait]
impl JobHandler for RefreshOlapViewsHandler {
    fn kind(&self) -> &str {
        "sys.refresh_olap_views"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        _payload: serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        let backend = self.db.conn().get_database_backend();
        let concurrent = self
            .db
            .conn()
            .execute_raw(Statement::from_string(
                backend,
                "REFRESH MATERIALIZED VIEW CONCURRENTLY telemetry_hourly_summary".to_string(),
            ))
            .await;
        if concurrent.is_err() {
            self.db
                .conn()
                .execute_raw(Statement::from_string(
                    backend,
                    "REFRESH MATERIALIZED VIEW telemetry_hourly_summary".to_string(),
                ))
                .await
                .map_err(|e| AppError::Database(format!("refresh OLAP view failed: {e}")))?;
        }
        ctx.report_progress(100, "OLAP materialized view refreshed")
            .await?;
        Ok(serde_json::json!({ "refreshed": "telemetry_hourly_summary" }))
    }
}

async fn ensure_system_jobs(jobs: &JobEngine) {
    let existing = jobs.list(200).await.unwrap_or_default();
    let specs = [
        JobSpec {
            name: "sys-ensure-telemetry-partitions".to_string(),
            kind: "sys.ensure_partitions".to_string(),
            schedule: JobSchedule::Interval { seconds: 86_400 },
            payload: serde_json::json!({}),
            max_attempts: 3,
        },
        JobSpec {
            name: "sys-refresh-olap-summary".to_string(),
            kind: "sys.refresh_olap_views".to_string(),
            schedule: JobSchedule::Interval { seconds: 300 },
            payload: serde_json::json!({}),
            max_attempts: 3,
        },
        JobSpec {
            name: "sys-purge-expired-trash".to_string(),
            kind: "sys.purge_expired_trash".to_string(),
            schedule: JobSchedule::Interval { seconds: 86_400 },
            payload: serde_json::json!({}),
            max_attempts: 3,
        },
    ];
    for spec in specs {
        if !existing.iter().any(|j| j.name == spec.name)
            && let Err(err) = jobs.enqueue(spec).await
        {
            tracing::warn!(error = %err, "failed to seed system background job");
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut config = AppConfig::from_env()?;
    let service_name = if config.service_name == "app" {
        config.event_worker_name.clone()
    } else {
        config.service_name.clone()
    };
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    let db = DbPool::connect(&config).await?;
    let http = HttpClientPool::build(&config)?;
    if config.openbao_hydrate {
        let secrets = OpenBaoClient::new(&config, http.clone());
        if let Err(err) = hydrate_config_secrets(&mut config, &secrets).await {
            tracing::warn!(error = %err, "openbao secret hydration failed in event-worker; continuing with env config");
        }
    }
    let config = Arc::new(config);
    let notifier = build_notifier(&config, http);
    let queue = QueuePool::connect(&config).await?;
    let publisher = JetStreamPublisher::new(queue);
    let dlq_publisher = publisher.clone();
    let consumer = publisher
        .ensure_pull_consumer(
            &config.nats_stream_name,
            &config.nats_consumer_name,
            subjects::ALL_EVENTS,
        )
        .await?;

    // Production JobEngine scheduler runs inside event-worker (survives removing scaffold-demo).
    let async_pool = AsyncTaskPool::new(config.async_pool_max_concurrency);
    let mut job_registry = JobRegistry::new();
    job_registry.register(Arc::new(EnsurePartitionsHandler {
        db: db.clone(),
        retention_days: config.telemetry_retention_days,
    }));
    job_registry.register(Arc::new(RefreshOlapViewsHandler { db: db.clone() }));
    job_registry.register(Arc::new(PurgeExpiredTrashHandler { db: db.clone() }));
    let job_store = Arc::new(SeaOrmJobStore::new(db.clone()));
    let jobs = JobEngine::new(job_store, Arc::new(job_registry), async_pool);
    ensure_system_jobs(&jobs).await;
    let (sched_tx, sched_rx) = tokio::sync::watch::channel(false);
    let scheduler_handle = jobs.spawn_scheduler(
        Duration::from_secs(5),
        8,
        Duration::from_secs(300),
        sched_rx.clone(),
    );

    // Post-commit ACK WritePool: JetStream messages are ACKed ONLY after PostgreSQL commits.
    let db_for_writer = db.clone();
    let writer = WritePool::spawn(
        config.write_pool_channel_capacity,
        config.write_pool_batch_size,
        Duration::from_millis(config.write_pool_flush_interval_ms),
        move |batch: Vec<PendingEvent>| {
            let db = db_for_writer.clone();
            async move {
                let rows: Vec<TelemetryRow> = batch.iter().map(|e| e.row.clone()).collect();
                match insert_telemetry_batch(&db, &rows).await {
                    Ok(count) => {
                        for ev in batch {
                            if let Err(err) = ev.msg.ack().await {
                                tracing::warn!(error = %err, "failed to ack committed event");
                            }
                        }
                        tracing::debug!(rows = count, "flushed and acked telemetry write batch");
                        Ok(())
                    }
                    Err(err) => {
                        metrics::counter!("event_worker_batch_failures_total").increment(1);
                        for ev in batch {
                            let _ = ev
                                .msg
                                .ack_with(app_pools::async_nats::jetstream::AckKind::Nak(None))
                                .await;
                        }
                        Err(err)
                    }
                }
            }
        },
    );

    let metrics_handle = _log_guard.metrics.clone();
    let metrics_addr = config.event_worker_metrics_bind.clone();
    let mut metrics_shutdown_rx = sched_rx.clone();
    let metrics_server_handle = tokio::spawn(async move {
        let app = Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .route(
                "/metrics",
                get(move || {
                    let h = metrics_handle.clone();
                    async move { render_metrics(&h) }
                }),
            );
        if let Ok(listener) = TcpListener::bind(&metrics_addr).await {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    while !*metrics_shutdown_rx.borrow() {
                        if metrics_shutdown_rx.changed().await.is_err() {
                            break;
                        }
                    }
                })
                .await;
        }
    });

    let mut messages = consumer.messages().await?;
    tracing::info!(
        stream = %config.nats_stream_name,
        consumer = %config.nats_consumer_name,
        "event-worker consuming messages with post-commit ACK"
    );

    let shutdown = app_http::shutdown_signal(service_name.clone());
    tokio::pin!(shutdown);

    loop {
        tokio::select! {
            () = &mut shutdown => {
                break;
            }
            maybe_msg = messages.next() => {
                match maybe_msg {
                    Some(Ok(msg)) => {
                        let parsed = serde_json::from_slice::<EventEnvelope<serde_json::Value>>(&msg.payload);
                        let row = match parsed {
                            Ok(env) => TelemetryRow {
                                id: env.event_id,
                                event_name: env.event_type,
                                service: service_name.clone(),
                                value: 1.0,
                                tags: serde_json::json!({ "correlation_id": env.correlation_id }),
                                recorded_at: env.occurred_at,
                            },
                            Err(err) => {
                                let dlq_subject = subjects::dead_letter(&msg.subject);
                                tracing::warn!(
                                    error = %err,
                                    subject = %msg.subject,
                                    dlq_subject = %dlq_subject,
                                    "malformed event payload; routing to dead-letter queue"
                                );
                                metrics::counter!("event_worker_dlq_total", "subject" => msg.subject.to_string()).increment(1);
                                if let Err(pub_err) = dlq_publisher
                                    .publish_raw(&dlq_subject, msg.payload.to_vec())
                                    .await
                                {
                                    tracing::error!(error = %pub_err, dlq_subject = %dlq_subject, "DLQ publish failed; nacking message");
                                    let _ = msg.ack_with(app_pools::async_nats::jetstream::AckKind::Nak(None)).await;
                                } else {
                                    let _ = notifier.send(&Notification {
                                        title: "Event routed to DLQ".to_string(),
                                        message: format!("Malformed event on '{}' moved to '{}'", msg.subject, dlq_subject),
                                        severity: NotifySeverity::Warning,
                                    }).await;
                                    if let Err(ack_err) = msg.ack().await {
                                        tracing::warn!(error = %ack_err, "failed to ack malformed message after DLQ publish");
                                    }
                                }
                                continue;
                            }
                        };

                        if let Err((pending, err)) = writer
                            .submit_or_return(PendingEvent { row, msg }, Duration::from_secs(2))
                            .await
                        {
                            metrics::counter!("event_worker_backpressure_naks_total").increment(1);
                            tracing::error!(error = %err, "write pool submit failed (backpressure); nacking message");
                            let _ = pending
                                .msg
                                .ack_with(app_pools::async_nats::jetstream::AckKind::Nak(Some(
                                    Duration::from_secs(5),
                                )))
                                .await;
                        }
                    }
                    Some(Err(err)) => {
                        tracing::error!(error = %err, "jetstream stream error");
                    }
                    None => break,
                }
            }
        }
    }

    let _ = sched_tx.send(true);
    let _ = scheduler_handle.await;
    let _ = metrics_server_handle.await;
    writer.shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_partition_names_prunes_only_old_months() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).expect("valid date");
        let names = vec![
            "telemetry_events_2026_06".to_string(),
            "telemetry_events_2026_08".to_string(),
            "telemetry_events_2026_11".to_string(),
            "telemetry_events_2026_12".to_string(),
            "telemetry_events_default".to_string(),
            "not_a_partition".to_string(),
        ];
        // 90 days before 2026-12-25 is 2026-09-26; months ending <= 2026-09-26 are 2026_06 and 2026_08.
        let pruned = expired_partition_names(&names, today, 90);
        assert_eq!(
            pruned,
            vec!["telemetry_events_2026_06", "telemetry_events_2026_08"]
        );
    }
}
