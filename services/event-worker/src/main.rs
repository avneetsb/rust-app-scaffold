//! `event-worker`: NATS JetStream consumer with post-commit batched [`WritePool`] persistence,
//! DLQ routing with owner alerts, and the production [`JobEngine`] background/cron scheduler.

use app_audit::{AuditStore, SeaOrmAuditStore};
use app_core::{AppError, AppResult};
use app_db::{TelemetryRow, insert_telemetry_batch};
use app_events::{EventEnvelope, EventPublisher, JetStreamPublisher, subjects};
use app_http::{hydrate_and_validate_config, render_metrics};
use app_jobs::{
    JobContext, JobEngine, JobHandler, JobRegistry, JobSchedule, JobSpec, SeaOrmJobStore,
};
use app_notify::{Notification, Notifier, NotifySeverity, build_notifier};
use app_pools::{AsyncTaskPool, DbPool, HttpClientPool, QueuePool, WritePool};
use async_trait::async_trait;
use axum::{Router, http::StatusCode, routing::get};
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, Utc};
use futures::StreamExt;
use sea_orm::{ConnectionTrait, Statement, TransactionTrait};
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
            let mut created_err: Option<String> = None;
            let sql = partition_create_sql(&part_name, start, end);
            if let Err(err) = self
                .db
                .conn()
                .execute_raw(Statement::from_string(backend, sql))
                .await
            {
                let msg = err.to_string();
                // If rows landed in `telemetry_events_default` before this partition existed,
                // move just this month's rows into a temp table, attach the partition, and re-insert atomically.
                if offset == 0 && msg.contains("telemetry_events_default") {
                    match self
                        .migrate_default_rows_and_attach(&part_name, start, end)
                        .await
                    {
                        Ok(()) => {
                            tracing::info!(partition = %part_name, "migrated default-partition rows and attached monthly partition");
                        }
                        Err(mig_err) => created_err = Some(mig_err.to_string()),
                    }
                } else {
                    created_err = Some(msg);
                }
            }
            if let Some(err_msg) = created_err {
                return Err(AppError::Database(format!(
                    "partition {part_name} failed: {err_msg}"
                )));
            }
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
                // ARCH_ALLOW_STATIC_SQL: part_name strictly formatted by expired_partition_names after YYYY_MM validation
                let drop_sql = format!("DROP TABLE IF EXISTS public.{part_name}");
                match self
                    .db
                    .conn()
                    .execute_raw(Statement::from_string(backend, drop_sql))
                    .await
                {
                    Ok(_) => pruned.push(part_name),
                    Err(err) => {
                        tracing::warn!(partition = %part_name, error = %err, "failed to drop expired telemetry partition");
                    }
                }
            }
        }

        ctx.report_progress(100, "monthly partitions ensured and pruned")
            .await?;
        Ok(serde_json::json!({ "partitions": ensured, "pruned": pruned }))
    }
}

fn partition_create_sql(part_name: &str, start: NaiveDate, end: NaiveDate) -> String {
    // ARCH_ALLOW_STATIC_SQL: partition identifier and bounds derived strictly from validated i32/u32/NaiveDate
    format!(
        "CREATE TABLE IF NOT EXISTS {part_name} PARTITION OF telemetry_events FOR VALUES FROM ('{start}T00:00:00Z') TO ('{end}T00:00:00Z')"
    )
}

fn default_partition_move_out_sql(start: NaiveDate, end: NaiveDate) -> (String, String) {
    // ARCH_ALLOW_STATIC_SQL: bounds are strictly formatted NaiveDate values in UTC
    let create_tmp =
        "CREATE TEMP TABLE _mig_part (LIKE telemetry_events) ON COMMIT DROP".to_string();
    let move_rows = format!(
        "WITH moved AS ( \
            DELETE FROM telemetry_events_default \
            WHERE recorded_at >= '{start}T00:00:00Z'::timestamptz \
              AND recorded_at < '{end}T00:00:00Z'::timestamptz \
            RETURNING * \
         ) \
         INSERT INTO _mig_part SELECT * FROM moved"
    );
    (create_tmp, move_rows)
}

impl EnsurePartitionsHandler {
    async fn migrate_default_rows_and_attach(
        &self,
        part_name: &str,
        start: NaiveDate,
        end: NaiveDate,
    ) -> AppResult<()> {
        if parse_partition_year_month(part_name).is_none() {
            return Err(AppError::Validation(
                "invalid partition identifier".to_string(),
            ));
        }
        let backend = self.db.conn().get_database_backend();
        let tx =
            self.db.conn().begin().await.map_err(|e| {
                AppError::Database(format!("begin partition migration tx failed: {e}"))
            })?;
        let (create_tmp, move_rows) = default_partition_move_out_sql(start, end);
        tx.execute_raw(Statement::from_string(backend, create_tmp))
            .await
            .map_err(|e| AppError::Database(format!("create partition temp table failed: {e}")))?;
        tx.execute_raw(Statement::from_string(backend, move_rows))
            .await
            .map_err(|e| AppError::Database(format!("move rows out of default failed: {e}")))?;
        let create_part = partition_create_sql(part_name, start, end);
        tx.execute_raw(Statement::from_string(backend, create_part))
            .await
            .map_err(|e| AppError::Database(format!("attach partition failed: {e}")))?;
        tx.execute_raw(Statement::from_string(
            backend,
            "INSERT INTO telemetry_events SELECT * FROM _mig_part".to_string(),
        ))
        .await
        .map_err(|e| AppError::Database(format!("re-insert migrated rows failed: {e}")))?;
        tx.commit().await.map_err(|e| {
            AppError::Database(format!("commit partition migration tx failed: {e}"))
        })?;
        Ok(())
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

/// Aggregate counts included in the weekly owner health digest notification.
#[derive(Debug, Clone, Default)]
struct WeeklyDigestStats {
    items_total: i64,
    jobs_succeeded_7d: i64,
    jobs_failed_7d: i64,
    active_trash: i64,
    audit_events_7d: i64,
    telemetry_partitions: i64,
}

fn format_weekly_digest(stats: &WeeklyDigestStats) -> (String, NotifySeverity) {
    let severity = if stats.jobs_failed_7d > 0 {
        NotifySeverity::Warning
    } else {
        NotifySeverity::Info
    };
    let msg = format!(
        "items={}, jobs_succeeded_7d={}, jobs_failed_7d={}, active_trash={}, audit_events_7d={}, telemetry_partitions={}",
        stats.items_total,
        stats.jobs_succeeded_7d,
        stats.jobs_failed_7d,
        stats.active_trash,
        stats.audit_events_7d,
        stats.telemetry_partitions,
    );
    (msg, severity)
}

/// Sends a weekly maintenance & health summary digest via [`Notifier`].
struct WeeklyMaintenanceHandler {
    db: DbPool,
    notifier: Arc<dyn Notifier>,
}

impl WeeklyMaintenanceHandler {
    async fn query_count(&self, sql: &str) -> i64 {
        let backend = self.db.conn().get_database_backend();
        match self
            .db
            .conn()
            .query_one_raw(Statement::from_string(backend, sql.to_string()))
            .await
        {
            Ok(Some(row)) => row.try_get::<i64>("", "cnt").unwrap_or(0),
            Ok(None) => 0,
            Err(err) => {
                tracing::warn!(error = %err, "weekly maintenance count query failed");
                0
            }
        }
    }
}

#[async_trait]
impl JobHandler for WeeklyMaintenanceHandler {
    fn kind(&self) -> &str {
        "sys.weekly_maintenance"
    }

    async fn execute(
        &self,
        ctx: JobContext,
        _payload: serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        let stats = WeeklyDigestStats {
            items_total: self
                .query_count("SELECT count(*)::bigint AS cnt FROM public.items")
                .await,
            jobs_succeeded_7d: self
                .query_count(
                    "SELECT count(*)::bigint AS cnt FROM public.job_runs \
                     WHERE status = 'succeeded' AND started_at >= NOW() - INTERVAL '7 days'",
                )
                .await,
            jobs_failed_7d: self
                .query_count(
                    "SELECT count(*)::bigint AS cnt FROM public.job_runs \
                     WHERE status = 'failed' AND started_at >= NOW() - INTERVAL '7 days'",
                )
                .await,
            active_trash: self
                .query_count(
                    "SELECT count(*)::bigint AS cnt FROM public.trash_bin WHERE restored_at IS NULL",
                )
                .await,
            audit_events_7d: self
                .query_count(
                    "SELECT count(*)::bigint AS cnt FROM public.audit_logs \
                     WHERE created_at >= NOW() - INTERVAL '7 days'",
                )
                .await,
            telemetry_partitions: self
                .query_count(
                    "SELECT count(*)::bigint AS cnt FROM pg_inherits i \
                     JOIN pg_class p ON p.oid = i.inhparent WHERE p.relname = 'telemetry_events'",
                )
                .await,
        };
        let (message, severity) = format_weekly_digest(&stats);
        if let Err(err) = self
            .notifier
            .send(&Notification {
                title: "Weekly Platform Health Digest".to_string(),
                message,
                severity,
            })
            .await
        {
            tracing::warn!(error = %err, "failed to send weekly maintenance digest");
        }
        ctx.report_progress(100, "weekly health digest sent")
            .await?;
        Ok(serde_json::json!({
            "items_total": stats.items_total,
            "jobs_succeeded_7d": stats.jobs_succeeded_7d,
            "jobs_failed_7d": stats.jobs_failed_7d,
            "active_trash": stats.active_trash,
            "audit_events_7d": stats.audit_events_7d,
            "telemetry_partitions": stats.telemetry_partitions,
        }))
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

async fn ensure_system_jobs(db: &DbPool, jobs: &JobEngine) {
    let backend = db.conn().get_database_backend();
    let specs = vec![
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
        JobSpec {
            name: "sys-weekly-maintenance-digest".to_string(),
            kind: "sys.weekly_maintenance".to_string(),
            schedule: JobSchedule::Interval { seconds: 604_800 },
            payload: serde_json::json!({}),
            max_attempts: 3,
        },
        // FACTORY_ANCHOR:worker_scheduled_jobs
    ];
    let tx = match db.conn().begin().await {
        Ok(tx) => tx,
        Err(err) => {
            tracing::warn!(error = %err, "failed to begin transaction for system job seeding");
            return;
        }
    };
    if let Err(err) = tx
        .execute_raw(Statement::from_string(
            backend,
            "SELECT pg_advisory_xact_lock(724091523811045123)".to_string(),
        ))
        .await
    {
        tracing::warn!(error = %err, "failed to acquire advisory lock for system job seeding");
        return;
    }
    for spec in specs {
        let existing = tx
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                "SELECT id, status FROM background_jobs WHERE kind = $1 ORDER BY created_at ASC LIMIT 1",
                [spec.kind.clone().into()],
            ))
            .await;
        match existing {
            Ok(Some(row)) => {
                let status = row.try_get::<String>("", "status").unwrap_or_default();
                let id = row.try_get::<uuid::Uuid>("", "id");
                if status == "failed"
                    && let Ok(job_id) = id
                {
                    let _ = tx
                        .execute_raw(Statement::from_sql_and_values(
                            backend,
                            "UPDATE background_jobs SET status = 'pending', attempts = 0, next_run_at = NOW(), updated_at = NOW() WHERE id = $1",
                            [job_id.into()],
                        ))
                        .await;
                    tracing::warn!(kind = %spec.kind, job_id = %job_id, "auto-healed failed system job back to pending");
                }
            }
            Ok(None) => {
                let kind = spec.kind.clone();
                let (schedule_type, cron_expr, interval_secs, next_run) = match &spec.schedule {
                    JobSchedule::Once => ("once", None, None, chrono::Utc::now()),
                    JobSchedule::Interval { seconds } => {
                        let next = chrono::Utc::now()
                            + chrono::Duration::seconds(i64::try_from(*seconds).unwrap_or(60));
                        (
                            "interval",
                            None,
                            Some(i64::try_from(*seconds).unwrap_or(60)),
                            next,
                        )
                    }
                    JobSchedule::Cron { expression } => {
                        let next = spec
                            .schedule
                            .next_run_after(chrono::Utc::now())
                            .unwrap_or_else(|_| chrono::Utc::now());
                        ("cron", Some(expression.clone()), None, next)
                    }
                };
                let effective_next = if kind == "sys.ensure_partitions" {
                    chrono::Utc::now()
                } else {
                    next_run
                };
                let job_id = uuid::Uuid::now_v7();
                let insert_res = tx
                    .execute_raw(Statement::from_sql_and_values(
                        backend,
                        "INSERT INTO background_jobs \
                         (id, name, kind, status, schedule_type, cron_expr, interval_secs, payload, progress_pct, progress_message, attempts, max_attempts, cancel_requested, next_run_at, created_at, updated_at) \
                         VALUES ($1, $2, $3, 'pending', $4, $5, $6, $7, 0, 'queued', 0, $8, FALSE, $9, NOW(), NOW())",
                        [
                            job_id.into(),
                            spec.name.clone().into(),
                            kind.clone().into(),
                            schedule_type.into(),
                            cron_expr.into(),
                            interval_secs.into(),
                            spec.payload.clone().into(),
                            spec.max_attempts.into(),
                            effective_next.into(),
                        ],
                    ))
                    .await;
                if let Err(err) = insert_res {
                    tracing::warn!(error = %err, kind = %kind, "failed to seed system background job");
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, kind = %spec.kind, "failed checking existing system job");
            }
        }
    }
    if let Err(err) = tx.commit().await {
        tracing::warn!(error = %err, "failed to commit system job seeding transaction");
    }
    let _ = jobs;
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = hydrate_and_validate_config("event-worker").await?;
    let service_name = config.service_name.clone();
    let _log_guard = app_telemetry::init(&service_name, &config)?;
    let config = Arc::new(config);

    let db = DbPool::connect(&config).await?;
    let http = HttpClientPool::build(&config)?;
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
    job_registry.register(Arc::new(WeeklyMaintenanceHandler {
        db: db.clone(),
        notifier: Arc::clone(&notifier),
    }));
    // FACTORY_ANCHOR:worker_job_registrations
    let job_store = Arc::new(SeaOrmJobStore::new(db.clone()));
    let jobs = JobEngine::new(job_store, Arc::new(job_registry), async_pool);
    ensure_system_jobs(&db, &jobs).await;
    let (sched_tx, sched_rx) = tokio::sync::watch::channel(false);
    let scheduler_handle = jobs.spawn_scheduler(
        Duration::from_secs(5),
        8,
        Duration::from_secs(300),
        sched_rx.clone(),
    );

    // Post-commit ACK WritePool with row-level poison-pill isolation so one bad event
    // never destroys an entire healthy batch.
    let db_for_writer = db.clone();
    let dlq_for_writer = dlq_publisher.clone();
    let notifier_for_writer = Arc::clone(&notifier);
    let writer = WritePool::spawn(
        config.write_pool_channel_capacity,
        config.write_pool_batch_size,
        Duration::from_millis(config.write_pool_flush_interval_ms),
        move |batch: Vec<PendingEvent>| {
            let db = db_for_writer.clone();
            let dlq = dlq_for_writer.clone();
            let notifier = Arc::clone(&notifier_for_writer);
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
                    Err(batch_err) => {
                        metrics::counter!("event_worker_batch_failures_total").increment(1);
                        tracing::warn!(error = %batch_err, size = batch.len(), "batch insert failed; falling back to per-row insert");
                        let mut dlq_count = 0_usize;
                        let mut last_dlq_error = String::new();
                        for ev in batch {
                            match insert_telemetry_batch(&db, std::slice::from_ref(&ev.row)).await {
                                Ok(_) => {
                                    let _ = ev.msg.ack().await;
                                }
                                Err(row_err) => {
                                    let is_validation = matches!(row_err, AppError::Validation(_));
                                    let delivered =
                                        ev.msg.info().map(|info| info.delivered).unwrap_or(1);
                                    if !is_validation && delivered < 5 {
                                        tracing::warn!(
                                            error = %row_err,
                                            subject = %ev.msg.subject,
                                            delivered,
                                            "transient DB error during event insert; scheduling JetStream redelivery"
                                        );
                                        let _ = ev
                                            .msg
                                            .ack_with(
                                                app_pools::async_nats::jetstream::AckKind::Nak(
                                                    Some(Duration::from_secs(5)),
                                                ),
                                            )
                                            .await;
                                        continue;
                                    }
                                    let dlq_subject = subjects::dead_letter(&ev.msg.subject);
                                    metrics::counter!("event_worker_dlq_total", "subject" => ev.msg.subject.to_string()).increment(1);
                                    tracing::error!(
                                        error = %row_err,
                                        subject = %ev.msg.subject,
                                        delivered,
                                        "poison-pill or exhausted event failed DB insert; moving to DLQ"
                                    );
                                    if dlq
                                        .publish_raw(&dlq_subject, ev.msg.payload.to_vec())
                                        .await
                                        .is_ok()
                                    {
                                        dlq_count += 1;
                                        last_dlq_error = format!(
                                            "Failed DB insert on '{}': {row_err}",
                                            ev.msg.subject
                                        );
                                        let _ = ev.msg.ack().await;
                                    } else {
                                        let _ = ev
                                            .msg
                                            .ack_with(
                                                app_pools::async_nats::jetstream::AckKind::Nak(
                                                    Some(Duration::from_secs(5)),
                                                ),
                                            )
                                            .await;
                                    }
                                }
                            }
                        }
                        if dlq_count > 0 {
                            let _ = notifier
                                .send(&Notification {
                                    title: format!("{dlq_count} event(s) routed to DLQ"),
                                    message: last_dlq_error,
                                    severity: NotifySeverity::Warning,
                                })
                                .await;
                        }
                        Ok(())
                    }
                }
            }
        },
    );

    let metrics_handle = _log_guard.metrics.clone();
    let metrics_addr = config.event_worker_metrics_bind.clone();
    let ready_db = db.clone();
    let ready_pub = publisher.clone();
    let mut metrics_shutdown_rx = sched_rx.clone();
    let listener = TcpListener::bind(&metrics_addr).await?;
    let metrics_server_handle = tokio::spawn(async move {
        let app = Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .route(
                "/readyz",
                get(move || {
                    let db = ready_db.clone();
                    let pub_ref = ready_pub.clone();
                    async move {
                        let db_ok = db.ping().await.is_ok();
                        let nats_ok = pub_ref.is_healthy();
                        if db_ok && nats_ok {
                            (StatusCode::OK, "ok")
                        } else {
                            (StatusCode::SERVICE_UNAVAILABLE, "degraded")
                        }
                    }
                }),
            )
            .route(
                "/metrics",
                get(move || {
                    let h = metrics_handle.clone();
                    async move { render_metrics(&h) }
                }),
            );
        if let Err(err) = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                while !*metrics_shutdown_rx.borrow() {
                    if metrics_shutdown_rx.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await
        {
            tracing::error!(error = %err, "event-worker metrics server exited with error");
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
                                service: env.source.unwrap_or_else(|| service_name.clone()),
                                value: 1.0,
                                tags: serde_json::json!({
                                    "correlation_id": env.correlation_id,
                                    "traceparent": env.traceparent,
                                }),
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
    let (sched_res, metrics_res, writer_res) =
        tokio::join!(scheduler_handle, metrics_server_handle, writer.shutdown());
    if let Err(err) = sched_res {
        tracing::warn!(error = %err, "scheduler task join error during shutdown");
    }
    if let Err(err) = metrics_res {
        tracing::warn!(error = %err, "metrics server join error during shutdown");
    }
    writer_res?;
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

    #[test]
    fn parse_partition_year_month_validates_strict_format() {
        assert_eq!(
            parse_partition_year_month("telemetry_events_2026_01"),
            Some((2026, 1))
        );
        assert_eq!(
            parse_partition_year_month("telemetry_events_2026_12"),
            Some((2026, 12))
        );
        for bad in [
            "telemetry_events_2026_00",
            "telemetry_events_2026_13",
            "telemetry_events_2026_1",
            "telemetry_events_26_01",
            "telemetry_events_default",
            "telemetry_events_2026_01; DROP TABLE items",
            "other_2026_01",
        ] {
            assert_eq!(
                parse_partition_year_month(bad),
                None,
                "expected None for '{bad}'"
            );
        }
    }

    #[test]
    fn expired_partition_names_handles_year_boundary_and_min_retention_clamp() {
        let jan_2027 = NaiveDate::from_ymd_opt(2027, 1, 15).expect("valid date");
        let names = vec![
            "telemetry_events_2026_09".to_string(),
            "telemetry_events_2026_10".to_string(),
            "telemetry_events_2026_12".to_string(),
            "telemetry_events_2027_01".to_string(),
        ];
        // 90 days before 2027-01-15 is 2026-10-17 -> 2026_09 ends 2026-10-01 <= cutoff.
        assert_eq!(
            expired_partition_names(&names, jan_2027, 90),
            vec!["telemetry_events_2026_09"]
        );
        // retention_days=0 clamps to 30 days (cutoff 2026-12-16) -> 2026_09 and 2026_10 expire, 2026_12 stays.
        assert_eq!(
            expired_partition_names(&names, jan_2027, 0),
            vec!["telemetry_events_2026_09", "telemetry_events_2026_10"]
        );
    }

    #[test]
    fn format_weekly_digest_sets_severity_and_includes_all_counts() {
        let healthy = WeeklyDigestStats {
            items_total: 12,
            jobs_succeeded_7d: 48,
            jobs_failed_7d: 0,
            active_trash: 1,
            audit_events_7d: 9,
            telemetry_partitions: 4,
        };
        let (msg, sev) = format_weekly_digest(&healthy);
        assert_eq!(sev, NotifySeverity::Info);
        assert!(msg.contains("items=12"));
        assert!(msg.contains("jobs_succeeded_7d=48"));
        assert!(msg.contains("jobs_failed_7d=0"));
        assert!(msg.contains("telemetry_partitions=4"));

        let degraded = WeeklyDigestStats {
            jobs_failed_7d: 3,
            ..healthy
        };
        let (warn_msg, warn_sev) = format_weekly_digest(&degraded);
        assert_eq!(warn_sev, NotifySeverity::Warning);
        assert!(warn_msg.contains("jobs_failed_7d=3"));
    }

    #[test]
    fn partition_migration_sql_uses_valid_cte_and_utc_bounds() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid start");
        let end = NaiveDate::from_ymd_opt(2027, 1, 1).expect("valid end");
        let create_sql = partition_create_sql("telemetry_events_2026_12", start, end);
        assert!(create_sql.contains("FROM ('2026-12-01T00:00:00Z') TO ('2027-01-01T00:00:00Z')"));

        let (create_tmp, move_sql) = default_partition_move_out_sql(start, end);
        assert_eq!(
            create_tmp,
            "CREATE TEMP TABLE _mig_part (LIKE telemetry_events) ON COMMIT DROP"
        );
        assert!(move_sql.contains("WITH moved AS"));
        assert!(move_sql.contains("DELETE FROM telemetry_events_default"));
        assert!(move_sql.contains("2026-12-01T00:00:00Z'::timestamptz"));
        assert!(move_sql.contains("2027-01-01T00:00:00Z'::timestamptz"));
        assert!(move_sql.contains("INSERT INTO _mig_part SELECT * FROM moved"));
        assert!(!move_sql.contains("CREATE TEMP TABLE _mig_part ON COMMIT DROP AS DELETE"));
    }
}
