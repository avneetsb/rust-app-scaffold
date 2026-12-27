//! Hexagonal background job & cron scheduler crate supporting long-running and recurring tasks.
//!
//! Architecture (Ports & Adapters):
//! - **Domain:** [`JobRecord`], [`JobRunRecord`], [`JobStatus`], [`JobSchedule`], [`JobSpec`].
//! - **Ports:** [`JobStore`] (persistence) and [`JobHandler`] (business logic).
//! - **Adapters:** [`SeaOrmJobStore`] (PostgreSQL via `app-pools::DbPool`) and [`InMemoryJobStore`].
//! - **Engine:** [`JobEngine`] runs due jobs via the bounded [`app_pools::AsyncTaskPool`] with
//!   exponential backoff retries, cooperative cancellation, cron rescheduling, tracing, and metrics.

use app_core::{AppError, AppResult};
use app_pools::{AsyncTaskPool, DbPool};
use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use cron::Schedule;
use sea_orm::{ConnectionTrait, FromQueryResult, Statement, TransactionTrait};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::Instrument;
use utoipa::ToSchema;
use uuid::Uuid;

/// Shared OpenAPI request payload to enqueue a one-shot or scheduled background job.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CreateJobRequest {
    /// Human-readable job label.
    pub name: String,
    /// Registered handler kind (e.g. `demo.long_task`).
    pub kind: String,
    /// Schedule type (`once`, `interval`, or `cron`).
    #[serde(default)]
    pub schedule_type: Option<String>,
    /// Positive interval in seconds when `schedule_type = "interval"`.
    #[serde(default)]
    pub interval_secs: Option<u64>,
    /// 6- or 7-field UTC cron expression when `schedule_type = "cron"`.
    #[serde(default)]
    pub cron_expr: Option<String>,
    /// Structured JSON payload passed to the handler.
    #[serde(default)]
    pub payload: serde_json::Value,
    /// Maximum retry attempts before marking `failed` (clamped `1..=10`).
    #[serde(default)]
    pub max_attempts: Option<i32>,
}

/// Strictly parse and validate a [`CreateJobRequest`] schedule (never silently coerces typos).
pub fn parse_job_schedule(
    schedule_type: Option<&str>,
    interval_secs: Option<u64>,
    cron_expr: Option<&str>,
) -> AppResult<JobSchedule> {
    let raw = schedule_type.unwrap_or("once").trim().to_ascii_lowercase();
    match raw.as_str() {
        "" | "once" => Ok(JobSchedule::Once),
        "interval" => {
            let secs = interval_secs.unwrap_or(0);
            if secs == 0 {
                return Err(AppError::Validation(
                    "interval_secs must be > 0 when schedule_type='interval'".to_string(),
                ));
            }
            Ok(JobSchedule::Interval { seconds: secs })
        }
        "cron" => {
            let expr = cron_expr.unwrap_or("").trim();
            if expr.is_empty() {
                return Err(AppError::Validation(
                    "cron_expr is required when schedule_type='cron'".to_string(),
                ));
            }
            let sched = JobSchedule::Cron {
                expression: expr.to_string(),
            };
            let _ = sched.next_run_after(Utc::now())?;
            Ok(sched)
        }
        other => Err(AppError::Validation(format!(
            "unsupported schedule_type '{other}'; expected once, interval, or cron"
        ))),
    }
}

/// Shared OpenAPI DTO representing a background job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobDto {
    /// Job UUID.
    pub id: Uuid,
    /// Human-readable label.
    pub name: String,
    /// Handler kind.
    pub kind: String,
    /// Status string.
    pub status: String,
    /// Schedule type string.
    pub schedule_type: String,
    /// Cron expression (when `cron`).
    pub cron_expr: Option<String>,
    /// Interval seconds (when `interval`).
    pub interval_secs: Option<i64>,
    /// Progress percentage (`0..=100`).
    pub progress_pct: i16,
    /// Latest progress message.
    pub progress_message: String,
    /// Attempts executed.
    pub attempts: i32,
    /// Maximum attempts.
    pub max_attempts: i32,
    /// Cancellation flag.
    pub cancel_requested: bool,
    /// Last error summary.
    pub last_error: Option<String>,
    /// Next scheduled run (UTC).
    pub next_run_at: Option<DateTime<Utc>>,
    /// Most recent run timestamp (UTC).
    pub last_run_at: Option<DateTime<Utc>>,
    /// Creation timestamp (UTC).
    pub created_at: DateTime<Utc>,
    /// Last update timestamp (UTC).
    pub updated_at: DateTime<Utc>,
}

impl From<JobRecord> for JobDto {
    fn from(r: JobRecord) -> Self {
        let (schedule_type, cron_expr, interval_secs) = r.schedule.as_db_fields();
        Self {
            id: r.id,
            name: r.name,
            kind: r.kind,
            status: r.status.as_str().to_string(),
            schedule_type: schedule_type.to_string(),
            cron_expr,
            interval_secs,
            progress_pct: r.progress_pct,
            progress_message: r.progress_message,
            attempts: r.attempts,
            max_attempts: r.max_attempts,
            cancel_requested: r.cancel_requested,
            last_error: r.last_error,
            next_run_at: r.next_run_at,
            last_run_at: r.last_run_at,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Shared OpenAPI DTO representing one execution attempt of a background job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobRunDto {
    /// Run UUID.
    pub id: Uuid,
    /// Parent job UUID.
    pub job_id: Uuid,
    /// Run status string.
    pub status: String,
    /// 1-based attempt number.
    pub attempt: i32,
    /// Structured output JSON.
    pub output: serde_json::Value,
    /// Error message when failed.
    pub error_message: Option<String>,
    /// Start timestamp (UTC).
    pub started_at: DateTime<Utc>,
    /// Completion timestamp (UTC).
    pub finished_at: Option<DateTime<Utc>>,
}

impl From<JobRunRecord> for JobRunDto {
    fn from(r: JobRunRecord) -> Self {
        Self {
            id: r.id,
            job_id: r.job_id,
            status: r.status.as_str().to_string(),
            attempt: r.attempt,
            output: r.output,
            error_message: r.error_message,
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

/// Shared OpenAPI response for job cancel requests.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobCancelResponse {
    /// Job UUID.
    pub id: Uuid,
    /// Whether cancellation was recorded.
    pub cancel_requested: bool,
}

// FACTORY_ANCHOR:job_mods

/// Lifecycle state of a background job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    /// Queued and waiting for `next_run_at`.
    Pending,
    /// Currently executing inside a worker slot.
    Running,
    /// Completed successfully (for `once` jobs).
    Succeeded,
    /// Exhausted retries and stopped.
    Failed,
    /// Cancelled cooperatively by user or operator.
    Cancelled,
}

impl JobStatus {
    /// Stable SQL/text representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse status stored in database.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw {
            "running" => Self::Running,
            "succeeded" => Self::Succeeded,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }
}

/// Scheduling strategy for a background job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobSchedule {
    /// Run once immediately (or at optional future time).
    Once,
    /// Repeat every `seconds` seconds.
    Interval {
        /// Positive repeat interval in seconds.
        seconds: u64,
    },
    /// Repeat according to a 6- or 7-field cron expression (UTC).
    Cron {
        /// Cron expression (e.g. `"0 */5 * * * *"`).
        expression: String,
    },
}

impl JobSchedule {
    /// Validate schedule rules and compute the next UTC execution instant.
    pub fn next_run_after(&self, now: DateTime<Utc>) -> AppResult<DateTime<Utc>> {
        match self {
            Self::Once => Ok(now),
            Self::Interval { seconds } => {
                if *seconds == 0 {
                    return Err(AppError::Validation(
                        "interval seconds must be > 0".to_string(),
                    ));
                }
                let delta = i64::try_from(*seconds)
                    .map_err(|_| AppError::Validation("interval seconds overflow".to_string()))?;
                Ok(now + ChronoDuration::seconds(delta))
            }
            Self::Cron { expression } => {
                let schedule = Schedule::from_str(expression)
                    .map_err(|e| AppError::Validation(format!("invalid cron expression: {e}")))?;
                schedule
                    .after(&now)
                    .next()
                    .ok_or_else(|| AppError::Validation("cron expression has no future run".into()))
            }
        }
    }

    /// Return `(schedule_type, cron_expr, interval_secs)` tuple for persistence.
    #[must_use]
    pub fn as_db_fields(&self) -> (&'static str, Option<String>, Option<i64>) {
        match self {
            Self::Once => ("once", None, None),
            Self::Interval { seconds } => ("interval", None, i64::try_from(*seconds).ok()),
            Self::Cron { expression } => ("cron", Some(expression.clone()), None),
        }
    }

    /// Reconstruct schedule from persistence columns.
    #[must_use]
    pub fn from_db_fields(
        schedule_type: &str,
        cron_expr: Option<String>,
        interval_secs: Option<i64>,
    ) -> Self {
        match schedule_type {
            "interval" => Self::Interval {
                seconds: interval_secs
                    .and_then(|v| u64::try_from(v).ok())
                    .unwrap_or(60),
            },
            "cron" => Self::Cron {
                expression: cron_expr.unwrap_or_else(|| "0 * * * * *".to_string()),
            },
            _ => Self::Once,
        }
    }
}

/// Request payload to create a background or scheduled job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSpec {
    /// Human-readable job label.
    pub name: String,
    /// Registered handler kind (e.g. `demo.long_task`).
    pub kind: String,
    /// Scheduling strategy.
    pub schedule: JobSchedule,
    /// Structured JSON arguments passed to the handler.
    pub payload: serde_json::Value,
    /// Maximum retry attempts before marking `failed`.
    pub max_attempts: i32,
}

/// Persistent background job record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    /// Unique job identifier (UUIDv7).
    pub id: Uuid,
    /// Human-readable name.
    pub name: String,
    /// Handler kind.
    pub kind: String,
    /// Current lifecycle state.
    pub status: JobStatus,
    /// Configured schedule.
    pub schedule: JobSchedule,
    /// JSON input payload.
    pub payload: serde_json::Value,
    /// Execution progress (`0..=100`).
    pub progress_pct: i16,
    /// Latest progress status message.
    pub progress_message: String,
    /// Attempts executed so far.
    pub attempts: i32,
    /// Maximum permitted attempts.
    pub max_attempts: i32,
    /// Cooperative cancellation flag.
    pub cancel_requested: bool,
    /// Last error summary if any.
    pub last_error: Option<String>,
    /// Next scheduled run timestamp (UTC).
    pub next_run_at: Option<DateTime<Utc>>,
    /// Timestamp of most recent execution attempt (UTC).
    pub last_run_at: Option<DateTime<Utc>>,
    /// Creation timestamp (UTC).
    pub created_at: DateTime<Utc>,
    /// Last mutation timestamp (UTC).
    pub updated_at: DateTime<Utc>,
}

/// Historical execution record for a single attempt of a job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRunRecord {
    /// Unique run identifier.
    pub id: Uuid,
    /// Parent job identifier.
    pub job_id: Uuid,
    /// Terminal status of this run attempt.
    pub status: JobStatus,
    /// 1-based attempt number.
    pub attempt: i32,
    /// Structured result output produced by the handler.
    pub output: serde_json::Value,
    /// Error summary if failed.
    pub error_message: Option<String>,
    /// Start timestamp (UTC).
    pub started_at: DateTime<Utc>,
    /// Completion timestamp (UTC).
    pub finished_at: Option<DateTime<Utc>>,
}

/// Execution context handed to every [`JobHandler`].
#[derive(Clone)]
pub struct JobContext {
    /// Parent job ID.
    pub job_id: Uuid,
    /// Attempt number (1-based).
    pub attempt: i32,
    store: Arc<dyn JobStore>,
}

impl JobContext {
    /// Report progress (`0..=100`) and a short message back to the persistent store.
    pub async fn report_progress(&self, pct: i16, message: impl Into<String>) -> AppResult<()> {
        let clamped = pct.clamp(0, 100);
        self.store
            .update_progress(self.job_id, clamped, &message.into())
            .await
    }

    /// Check whether an operator requested cooperative cancellation for this job.
    pub async fn is_cancelled(&self) -> AppResult<bool> {
        Ok(self
            .store
            .get(self.job_id)
            .await?
            .is_some_and(|job| job.cancel_requested))
    }
}

/// Port implemented by domain tasks executed by [`JobEngine`].
#[async_trait]
pub trait JobHandler: Send + Sync {
    /// Unique handler kind key (e.g. `demo.long_task`).
    fn kind(&self) -> &str;

    /// Execute the task using `ctx` for progress reporting & cancellation checks.
    async fn execute(
        &self,
        ctx: JobContext,
        payload: serde_json::Value,
    ) -> AppResult<serde_json::Value>;
}

/// Canonical allowlist of built-in job kinds registered by `event-worker` / `scaffold-demo`.
pub const BUILTIN_SYSTEM_JOB_KINDS: &[&str] = &[
    "sys.ensure_partitions",
    "sys.refresh_olap_views",
    "sys.purge_expired_trash",
    "sys.weekly_maintenance",
    "demo.long_task",
];

/// Persistence port decoupling job scheduling from any specific database.
#[async_trait]
pub trait JobStore: Send + Sync {
    /// Persist a new job record.
    async fn create(&self, spec: JobSpec) -> AppResult<JobRecord>;
    /// Retrieve a job by ID.
    async fn get(&self, id: Uuid) -> AppResult<Option<JobRecord>>;
    /// List recent jobs ordered newest first.
    async fn list(&self, limit: u64) -> AppResult<Vec<JobRecord>>;
    /// Atomically claim up to `limit` pending jobs due at or before `now`, strictly filtered
    /// to the handler `kinds` registered by the calling worker so sibling workers never sabotage
    /// each other's jobs.
    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        kinds: &[String],
        limit: u64,
    ) -> AppResult<Vec<JobRecord>>;
    /// Update progress percentage and message.
    async fn update_progress(&self, id: Uuid, pct: i16, message: &str) -> AppResult<()>;
    /// Refresh a running job's lease timestamp (`updated_at`) without overwriting progress fields.
    async fn touch_lease(&self, id: Uuid) -> AppResult<()> {
        let _ = id;
        Ok(())
    }
    /// Mark a run complete; recurring jobs are rescheduled back to `pending`.
    async fn mark_completed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        output: serde_json::Value,
        next_run: Option<DateTime<Utc>>,
    ) -> AppResult<()>;
    /// Mark a run failed; retry with backoff if attempts remain.
    async fn mark_failed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        error: &str,
        retry_at: Option<DateTime<Utc>>,
    ) -> AppResult<()>;
    /// Mark a job cancelled cooperatively.
    async fn request_cancel(&self, id: Uuid) -> AppResult<bool>;
    /// Recover jobs stuck in `running` longer than `stale_before` (e.g. after worker crash).
    async fn recover_stale_running(&self, stale_before: DateTime<Utc>) -> AppResult<u64>;
    /// Insert the opening `running` record for an attempt.
    async fn start_run(&self, job_id: Uuid, attempt: i32) -> AppResult<Uuid>;
    /// List recent execution runs for a job.
    async fn list_runs(&self, job_id: Uuid, limit: u64) -> AppResult<Vec<JobRunRecord>>;
}

/// Registry mapping handler kind strings to [`JobHandler`] implementations.
#[derive(Default)]
pub struct JobRegistry {
    handlers: HashMap<String, Arc<dyn JobHandler>>,
}

impl JobRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }

    /// Register a handler implementation.
    pub fn register(&mut self, handler: Arc<dyn JobHandler>) {
        self.handlers.insert(handler.kind().to_string(), handler);
    }

    /// Fetch a registered handler by kind.
    #[must_use]
    pub fn get(&self, kind: &str) -> Option<Arc<dyn JobHandler>> {
        self.handlers.get(kind).cloned()
    }

    /// Return sorted list of registered handler kinds.
    #[must_use]
    pub fn kinds(&self) -> Vec<String> {
        let mut out: Vec<String> = self.handlers.keys().cloned().collect();
        out.sort();
        out
    }
}

/// Orchestrator polling due jobs and executing them via the bounded [`AsyncTaskPool`].
#[derive(Clone)]
pub struct JobEngine {
    store: Arc<dyn JobStore>,
    registry: Arc<JobRegistry>,
    async_pool: AsyncTaskPool,
}

impl JobEngine {
    /// Construct a new job engine backed by any [`JobStore`] port.
    #[must_use]
    pub fn new(
        store: Arc<dyn JobStore>,
        registry: Arc<JobRegistry>,
        async_pool: AsyncTaskPool,
    ) -> Self {
        Self {
            store,
            registry,
            async_pool,
        }
    }

    /// Enqueue a new one-shot or scheduled job.
    pub async fn enqueue(&self, spec: JobSpec) -> AppResult<JobRecord> {
        if spec.name.trim().is_empty() {
            return Err(AppError::Validation("job name cannot be empty".to_string()));
        }
        if self.registry.get(&spec.kind).is_none() {
            return Err(AppError::NotFound(format!(
                "unregistered job kind '{}'",
                spec.kind
            )));
        }
        let rec = self.store.create(spec).await?;
        metrics::counter!("jobs_enqueued_total", "kind" => rec.kind.clone()).increment(1);
        tracing::info!(job_id = %rec.id, kind = %rec.kind, "background job enqueued");
        Ok(rec)
    }

    /// List recent jobs.
    pub async fn list(&self, limit: u64) -> AppResult<Vec<JobRecord>> {
        self.store.list(limit).await
    }

    /// Get a job by ID.
    pub async fn get(&self, id: Uuid) -> AppResult<Option<JobRecord>> {
        self.store.get(id).await
    }

    /// Request cooperative cancellation.
    pub async fn cancel(&self, id: Uuid) -> AppResult<bool> {
        self.store.request_cancel(id).await
    }

    /// Fetch run history for a job.
    pub async fn runs(&self, job_id: Uuid, limit: u64) -> AppResult<Vec<JobRunRecord>> {
        self.store.list_runs(job_id, limit).await
    }

    /// Registered handler kinds.
    #[must_use]
    pub fn kinds(&self) -> Vec<String> {
        self.registry.kinds()
    }

    /// Execute one scheduler poll cycle, claiming and dispatching due jobs registered on this worker.
    pub async fn poll_once(&self, max_batch: u64) -> AppResult<usize> {
        let kinds = self.registry.kinds();
        if kinds.is_empty() {
            return Ok(0);
        }
        let available = self.async_pool.available();
        if available == 0 {
            return Ok(0);
        }
        let bounded = max_batch.min(u64::try_from(available).unwrap_or(1).max(1));
        let now = Utc::now();
        let claimed = self.store.claim_due(now, &kinds, bounded).await?;
        let count = claimed.len();
        for job in claimed {
            let engine = self.clone();
            tokio::spawn(async move {
                engine.run_job(job).await;
            });
        }
        Ok(count)
    }

    /// Recover jobs stuck in `running` longer than `stale_timeout`.
    pub async fn recover_stale(&self, stale_timeout: Duration) -> AppResult<u64> {
        let delta = i64::try_from(stale_timeout.as_secs()).unwrap_or(300);
        let cutoff = Utc::now() - ChronoDuration::seconds(delta);
        let count = self.store.recover_stale_running(cutoff).await?;
        if count > 0 {
            tracing::warn!(recovered = count, "recovered stale running background jobs");
        }
        Ok(count)
    }

    /// Spawn a background polling loop that bounds claims by available permits, filters strictly
    /// by this worker's registered handler kinds, heartbeats active job leases, recovers stale
    /// jobs, and drains in-flight jobs cleanly on shutdown.
    pub fn spawn_scheduler(
        self,
        poll_interval: Duration,
        max_batch: u64,
        stale_timeout: Duration,
        mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            if let Err(err) = self.recover_stale(stale_timeout).await {
                tracing::error!(error = %err, "initial stale job recovery failed");
            }
            let safe_interval = poll_interval.max(Duration::from_millis(20));
            let mut interval = tokio::time::interval(safe_interval);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut ticks: u64 = 0;
            let mut active_tasks: tokio::task::JoinSet<()> = tokio::task::JoinSet::new();
            let kinds = self.registry.kinds();
            loop {
                while let Some(res) = active_tasks.try_join_next() {
                    if let Err(err) = res {
                        tracing::error!(error = %err, "background job task panicked or cancelled");
                    }
                }
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            tracing::info!(
                                in_flight = active_tasks.len(),
                                "job scheduler received shutdown signal; draining active jobs"
                            );
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        ticks = ticks.wrapping_add(1);
                        if ticks.is_multiple_of(30)
                            && let Err(err) = self.recover_stale(stale_timeout).await
                        {
                            tracing::error!(error = %err, "periodic stale job recovery failed");
                        }
                        if kinds.is_empty() {
                            continue;
                        }
                        let free_slots = self.async_pool.available();
                        if free_slots == 0 {
                            continue;
                        }
                        let bounded = max_batch.min(u64::try_from(free_slots).unwrap_or(1).max(1));
                        let hb_interval = (stale_timeout / 3).max(Duration::from_secs(5));
                        match self.store.claim_due(Utc::now(), &kinds, bounded).await {
                            Ok(claimed) => {
                                for job in claimed {
                                    let engine = self.clone();
                                    active_tasks.spawn(async move {
                                        engine.run_job_with_heartbeat(job, hb_interval).await;
                                    });
                                }
                            }
                            Err(err) => {
                                tracing::error!(error = %err, "job scheduler poll cycle failed");
                            }
                        }
                    }
                }
            }
            let drain = tokio::time::timeout(Duration::from_secs(20), async {
                while active_tasks.join_next().await.is_some() {}
            })
            .await;
            if drain.is_err() {
                tracing::warn!(
                    remaining = active_tasks.len(),
                    "job scheduler drain timed out; aborting remaining tasks"
                );
                active_tasks.abort_all();
            }
        })
    }

    async fn run_job(&self, job: JobRecord) {
        self.run_job_with_heartbeat(job, Duration::from_secs(60))
            .await;
    }

    async fn run_job_with_heartbeat(&self, job: JobRecord, heartbeat_interval: Duration) {
        struct ActiveJobGuard;
        impl Drop for ActiveJobGuard {
            fn drop(&mut self) {
                metrics::gauge!("jobs_active").decrement(1.0);
            }
        }

        let attempt = job.attempts + 1;
        let span = tracing::info_span!(
            "job.execute",
            job_id = %job.id,
            job_kind = %job.kind,
            attempt = attempt,
        );

        async move {
            let run_id = match self.store.start_run(job.id, attempt).await {
                Ok(id) => id,
                Err(err) => {
                    tracing::error!(error = %err, "failed to record job run start");
                    let _ = self
                        .store
                        .mark_failed(&job, Uuid::nil(), &format!("start_run failed: {err}"), None)
                        .await;
                    return;
                }
            };

            let Some(handler) = self.registry.get(&job.kind) else {
                let _ = self
                    .store
                    .mark_failed(&job, run_id, "handler not registered", None)
                    .await;
                return;
            };

            metrics::gauge!("jobs_active").increment(1.0);
            let _active_guard = ActiveJobGuard;
            let start = Instant::now();
            let ctx = JobContext {
                job_id: job.id,
                attempt,
                store: Arc::clone(&self.store),
            };

            // Lease heartbeat keeps `updated_at` fresh for long-running jobs without overwriting
            // progress reported concurrently by the handler.
            let (hb_tx, mut hb_rx) = tokio::sync::watch::channel(false);
            let hb_store = Arc::clone(&self.store);
            let hb_job_id = job.id;
            let hb_every = heartbeat_interval.max(Duration::from_secs(5));
            let hb_task = tokio::spawn(async move {
                let mut ticker = tokio::time::interval(hb_every);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                ticker.tick().await;
                loop {
                    tokio::select! {
                        _ = hb_rx.changed() => {
                            if *hb_rx.borrow() { break; }
                        }
                        _ = ticker.tick() => {
                            let _ = hb_store.touch_lease(hb_job_id).await;
                        }
                    }
                }
            });

            let result = self
                .async_pool
                .run_bounded(handler.execute(ctx, job.payload.clone()))
                .await;
            let _ = hb_tx.send(true);
            let _ = hb_task.await;

            let elapsed = start.elapsed().as_secs_f64();
            metrics::histogram!("job_duration_seconds", "kind" => job.kind.clone()).record(elapsed);

            match result {
                Ok(Ok(output)) => {
                    let next_run = match job.schedule {
                        JobSchedule::Once => None,
                        ref sched => sched.next_run_after(Utc::now()).ok(),
                    };
                    if let Err(err) = self.store.mark_completed(&job, run_id, output, next_run).await {
                        tracing::error!(error = %err, "failed to mark job completed");
                    } else {
                        metrics::counter!("jobs_completed_total", "kind" => job.kind.clone())
                            .increment(1);
                    }
                }
                Ok(Err(err)) | Err(err) => {
                    // Check live cancel_requested flag so mid-run cancellation never reschedules.
                    let live_cancelled = self
                        .store
                        .get(job.id)
                        .await
                        .ok()
                        .flatten()
                        .is_some_and(|j| j.cancel_requested)
                        || job.cancel_requested;
                    let retry_at = if live_cancelled {
                        None
                    } else if attempt < job.max_attempts {
                        let backoff_secs = 2_i64
                            .saturating_pow(u32::try_from(attempt).unwrap_or(1))
                            .min(300);
                        Some(Utc::now() + ChronoDuration::seconds(backoff_secs))
                    } else {
                        // Recurring scheduled jobs resume on their next cadence rather than dying forever.
                        match job.schedule {
                            JobSchedule::Once => None,
                            ref sched => sched.next_run_after(Utc::now()).ok(),
                        }
                    };
                    let _ = self
                        .store
                        .mark_failed(&job, run_id, &err.to_string(), retry_at)
                        .await;
                    metrics::counter!("jobs_failed_total", "kind" => job.kind.clone()).increment(1);
                    tracing::warn!(error = %err, cancelled = live_cancelled, retry_at = ?retry_at, "background job attempt failed");
                }
            }
        }
        .instrument(span)
        .await;
    }
}

/// PostgreSQL adapter implementing [`JobStore`] over the enforced [`DbPool`].
#[derive(Clone)]
pub struct SeaOrmJobStore {
    db: DbPool,
}

impl SeaOrmJobStore {
    /// Construct a PostgreSQL-backed job store.
    #[must_use]
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }
}

#[derive(Debug, FromQueryResult)]
struct JobDbRow {
    id: Uuid,
    name: String,
    kind: String,
    status: String,
    schedule_type: String,
    cron_expr: Option<String>,
    interval_secs: Option<i64>,
    payload: serde_json::Value,
    progress_pct: i16,
    progress_message: String,
    attempts: i32,
    max_attempts: i32,
    cancel_requested: bool,
    last_error: Option<String>,
    next_run_at: Option<DateTime<Utc>>,
    last_run_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<JobDbRow> for JobRecord {
    fn from(r: JobDbRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            kind: r.kind,
            status: JobStatus::parse(&r.status),
            schedule: JobSchedule::from_db_fields(&r.schedule_type, r.cron_expr, r.interval_secs),
            payload: r.payload,
            progress_pct: r.progress_pct,
            progress_message: r.progress_message,
            attempts: r.attempts,
            max_attempts: r.max_attempts,
            cancel_requested: r.cancel_requested,
            last_error: r.last_error,
            next_run_at: r.next_run_at,
            last_run_at: r.last_run_at,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, FromQueryResult)]
struct RunDbRow {
    id: Uuid,
    job_id: Uuid,
    status: String,
    attempt: i32,
    output: serde_json::Value,
    error_message: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

impl From<RunDbRow> for JobRunRecord {
    fn from(r: RunDbRow) -> Self {
        Self {
            id: r.id,
            job_id: r.job_id,
            status: JobStatus::parse(&r.status),
            attempt: r.attempt,
            output: r.output,
            error_message: r.error_message,
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

#[async_trait]
impl JobStore for SeaOrmJobStore {
    async fn create(&self, spec: JobSpec) -> AppResult<JobRecord> {
        let now = Utc::now();
        let next_run = spec.schedule.next_run_after(now)?;
        let (schedule_type, cron_expr, interval_secs) = spec.schedule.as_db_fields();
        let id = Uuid::now_v7();
        let max_attempts = spec.max_attempts.max(1);
        let backend = self.db.conn().get_database_backend();

        let stmt = Statement::from_sql_and_values(
            backend,
            r#"
            INSERT INTO background_jobs
                (id, name, kind, status, schedule_type, cron_expr, interval_secs, payload, max_attempts, next_run_at, created_at, updated_at)
            VALUES ($1,$2,$3,'pending',$4,$5,$6,$7,$8,$9,$10,$10)
            RETURNING *
            "#,
            [
                id.into(),
                spec.name.into(),
                spec.kind.into(),
                schedule_type.into(),
                cron_expr.into(),
                interval_secs.into(),
                spec.payload.into(),
                max_attempts.into(),
                next_run.into(),
                now.into(),
            ],
        );

        let row = JobDbRow::find_by_statement(stmt)
            .one(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("insert job failed: {e}")))?
            .ok_or_else(|| AppError::Database("insert job returned empty row".to_string()))?;
        Ok(row.into())
    }

    async fn get(&self, id: Uuid) -> AppResult<Option<JobRecord>> {
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "SELECT * FROM background_jobs WHERE id = $1",
            [id.into()],
        );
        let row = JobDbRow::find_by_statement(stmt)
            .one(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("get job failed: {e}")))?;
        Ok(row.map(Into::into))
    }

    async fn list(&self, limit: u64) -> AppResult<Vec<JobRecord>> {
        let bounded = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "SELECT * FROM background_jobs ORDER BY created_at DESC LIMIT $1",
            [bounded.into()],
        );
        let rows = JobDbRow::find_by_statement(stmt)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("list jobs failed: {e}")))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        kinds: &[String],
        limit: u64,
    ) -> AppResult<Vec<JobRecord>> {
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        let bounded = i64::try_from(limit.clamp(1, 100)).unwrap_or(10);
        let backend = self.db.conn().get_database_backend();
        let mut values: Vec<sea_orm::Value> = Vec::with_capacity(kinds.len() + 2);
        values.push(now.into());
        values.push(bounded.into());
        let mut placeholders = Vec::with_capacity(kinds.len());
        for (idx, kind) in kinds.iter().enumerate() {
            placeholders.push(format!("${}", idx + 3));
            values.push(kind.clone().into());
        }
        // ARCH_ALLOW_STATIC_SQL: dynamic positional placeholders ($3..$N) only; all kind values are bound via SeaORM parameters
        let sql = format!(
            "UPDATE background_jobs \
             SET status = 'running', last_run_at = $1, updated_at = $1, progress_pct = 0, progress_message = 'started' \
             WHERE id IN ( \
                 SELECT id FROM background_jobs \
                 WHERE status = 'pending' AND cancel_requested = FALSE AND next_run_at <= $1 \
                   AND kind IN ({}) \
                 ORDER BY next_run_at ASC \
                 LIMIT $2 \
                 FOR UPDATE SKIP LOCKED \
             ) \
             RETURNING *",
            placeholders.join(", ")
        );
        let stmt = Statement::from_sql_and_values(backend, sql, values);
        let rows = JobDbRow::find_by_statement(stmt)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("claim due jobs failed: {e}")))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_progress(&self, id: Uuid, pct: i16, message: &str) -> AppResult<()> {
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "UPDATE background_jobs SET progress_pct = $1, progress_message = $2, updated_at = NOW() WHERE id = $3",
            [pct.into(), message.to_string().into(), id.into()],
        );
        self.db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("update job progress failed: {e}")))?;
        Ok(())
    }

    async fn touch_lease(&self, id: Uuid) -> AppResult<()> {
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "UPDATE background_jobs SET updated_at = NOW() WHERE id = $1 AND status = 'running'",
            [id.into()],
        );
        self.db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("touch job lease failed: {e}")))?;
        Ok(())
    }

    async fn mark_completed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        output: serde_json::Value,
        next_run: Option<DateTime<Utc>>,
    ) -> AppResult<()> {
        let backend = self.db.conn().get_database_backend();
        let now = Utc::now();

        let tx = self
            .db
            .conn()
            .begin()
            .await
            .map_err(|e| AppError::Database(format!("begin complete job tx failed: {e}")))?;

        #[derive(Debug, FromQueryResult)]
        struct CancelFlagRow {
            cancel_requested: bool,
        }
        let flag_stmt = Statement::from_sql_and_values(
            backend,
            "SELECT cancel_requested FROM background_jobs WHERE id = $1 FOR UPDATE",
            [job.id.into()],
        );
        let live_cancelled = CancelFlagRow::find_by_statement(flag_stmt)
            .one(&tx)
            .await
            .map_err(|e| AppError::Database(format!("lock job row failed: {e}")))?
            .is_some_and(|r| r.cancel_requested);

        let next_status = if live_cancelled {
            JobStatus::Cancelled.as_str()
        } else if next_run.is_some() {
            JobStatus::Pending.as_str()
        } else {
            JobStatus::Succeeded.as_str()
        };
        let effective_next_run = if live_cancelled { None } else { next_run };

        let run_stmt = Statement::from_sql_and_values(
            backend,
            "UPDATE job_runs SET status = $1, output = $2, finished_at = $3 WHERE id = $4",
            [
                if live_cancelled {
                    "cancelled"
                } else {
                    "succeeded"
                }
                .into(),
                output.into(),
                now.into(),
                run_id.into(),
            ],
        );
        tx.execute_raw(run_stmt)
            .await
            .map_err(|e| AppError::Database(format!("update job run failed: {e}")))?;

        let job_stmt = Statement::from_sql_and_values(
            backend,
            r#"
            UPDATE background_jobs
            SET status = $1, attempts = $2, progress_pct = 100, progress_message = $6,
                last_error = NULL, next_run_at = $3, updated_at = $4
            WHERE id = $5
            "#,
            [
                next_status.into(),
                (if effective_next_run.is_some() {
                    0
                } else {
                    job.attempts + 1
                })
                .into(),
                effective_next_run.into(),
                now.into(),
                job.id.into(),
                if live_cancelled {
                    "cancelled"
                } else {
                    "completed"
                }
                .into(),
            ],
        );
        tx.execute_raw(job_stmt)
            .await
            .map_err(|e| AppError::Database(format!("complete job failed: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| AppError::Database(format!("commit complete job tx failed: {e}")))?;
        Ok(())
    }

    async fn mark_failed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        error: &str,
        retry_at: Option<DateTime<Utc>>,
    ) -> AppResult<()> {
        let backend = self.db.conn().get_database_backend();
        let now = Utc::now();
        let tx = self
            .db
            .conn()
            .begin()
            .await
            .map_err(|e| AppError::Database(format!("begin fail job tx failed: {e}")))?;

        #[derive(Debug, FromQueryResult)]
        struct CancelFlagRow {
            cancel_requested: bool,
        }
        let flag_stmt = Statement::from_sql_and_values(
            backend,
            "SELECT cancel_requested FROM background_jobs WHERE id = $1 FOR UPDATE",
            [job.id.into()],
        );
        let live_cancelled = CancelFlagRow::find_by_statement(flag_stmt)
            .one(&tx)
            .await
            .map_err(|e| AppError::Database(format!("lock job row failed: {e}")))?
            .is_some_and(|r| r.cancel_requested);

        let effective_retry = if live_cancelled { None } else { retry_at };
        let run_status = if live_cancelled {
            "cancelled"
        } else {
            "failed"
        };
        let next_status = if live_cancelled {
            JobStatus::Cancelled.as_str()
        } else if effective_retry.is_some() {
            JobStatus::Pending.as_str()
        } else {
            JobStatus::Failed.as_str()
        };

        let run_stmt = Statement::from_sql_and_values(
            backend,
            "UPDATE job_runs SET status = $1, error_message = $2, finished_at = $3 WHERE id = $4",
            [
                run_status.into(),
                error.to_string().into(),
                now.into(),
                run_id.into(),
            ],
        );
        tx.execute_raw(run_stmt)
            .await
            .map_err(|e| AppError::Database(format!("fail job run failed: {e}")))?;

        let next_attempts = if !live_cancelled
            && effective_retry.is_some()
            && !matches!(job.schedule, JobSchedule::Once)
            && job.attempts + 1 >= job.max_attempts
        {
            0
        } else {
            job.attempts + 1
        };

        let job_stmt = Statement::from_sql_and_values(
            backend,
            r#"
            UPDATE background_jobs
            SET status = $1, attempts = $2, last_error = $3, next_run_at = $4, updated_at = $5
            WHERE id = $6
            "#,
            [
                next_status.into(),
                next_attempts.into(),
                error.to_string().into(),
                effective_retry.into(),
                now.into(),
                job.id.into(),
            ],
        );
        tx.execute_raw(job_stmt)
            .await
            .map_err(|e| AppError::Database(format!("fail job update failed: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| AppError::Database(format!("commit fail job tx failed: {e}")))?;
        Ok(())
    }

    async fn request_cancel(&self, id: Uuid) -> AppResult<bool> {
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            r#"
            UPDATE background_jobs
            SET cancel_requested = TRUE,
                status = CASE WHEN status = 'pending' THEN 'cancelled' ELSE status END,
                next_run_at = CASE WHEN status = 'pending' THEN NULL ELSE next_run_at END,
                updated_at = NOW()
            WHERE id = $1 AND status IN ('pending', 'running')
            "#,
            [id.into()],
        );
        let res = self
            .db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("cancel job failed: {e}")))?;
        Ok(res.rows_affected() > 0)
    }

    async fn recover_stale_running(&self, stale_before: DateTime<Utc>) -> AppResult<u64> {
        let backend = self.db.conn().get_database_backend();
        let tx = self
            .db
            .conn()
            .begin()
            .await
            .map_err(|e| AppError::Database(format!("begin recover stale tx failed: {e}")))?;
        let close_runs = Statement::from_sql_and_values(
            backend,
            r#"
            UPDATE job_runs
            SET status = 'failed',
                error_message = 'recovered stale running lease after worker restart',
                finished_at = NOW()
            WHERE status = 'running'
              AND job_id IN (SELECT id FROM background_jobs WHERE status = 'running' AND updated_at < $1)
            "#,
            [stale_before.into()],
        );
        tx.execute_raw(close_runs)
            .await
            .map_err(|e| AppError::Database(format!("close orphaned job runs failed: {e}")))?;
        let stmt = Statement::from_sql_and_values(
            backend,
            r#"
            UPDATE background_jobs
            SET status = CASE
                    WHEN cancel_requested = TRUE THEN 'cancelled'
                    WHEN schedule_type <> 'once' THEN 'pending'
                    WHEN attempts + 1 < max_attempts THEN 'pending'
                    ELSE 'failed'
                END,
                attempts = CASE
                    WHEN cancel_requested = TRUE THEN attempts + 1
                    WHEN schedule_type <> 'once' AND attempts + 1 >= max_attempts THEN 0
                    ELSE attempts + 1
                END,
                last_error = 'recovered stale running job after worker restart',
                next_run_at = CASE
                    WHEN cancel_requested = TRUE THEN NULL
                    WHEN schedule_type <> 'once' THEN NOW()
                    WHEN attempts + 1 < max_attempts THEN NOW()
                    ELSE NULL
                END,
                updated_at = NOW()
            WHERE status = 'running' AND updated_at < $1
            "#,
            [stale_before.into()],
        );
        let res = tx
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("recover stale jobs failed: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| AppError::Database(format!("commit recover stale tx failed: {e}")))?;
        Ok(res.rows_affected())
    }

    async fn start_run(&self, job_id: Uuid, attempt: i32) -> AppResult<Uuid> {
        let id = Uuid::now_v7();
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "INSERT INTO job_runs (id, job_id, status, attempt, started_at) VALUES ($1,$2,'running',$3,NOW())",
            [id.into(), job_id.into(), attempt.into()],
        );
        self.db
            .conn()
            .execute_raw(stmt)
            .await
            .map_err(|e| AppError::Database(format!("start job run failed: {e}")))?;
        Ok(id)
    }

    async fn list_runs(&self, job_id: Uuid, limit: u64) -> AppResult<Vec<JobRunRecord>> {
        let bounded = i64::try_from(limit.clamp(1, 100)).unwrap_or(20);
        let backend = self.db.conn().get_database_backend();
        let stmt = Statement::from_sql_and_values(
            backend,
            "SELECT * FROM job_runs WHERE job_id = $1 ORDER BY started_at DESC LIMIT $2",
            [job_id.into(), bounded.into()],
        );
        let rows = RunDbRow::find_by_statement(stmt)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("list job runs failed: {e}")))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

/// Fast in-memory [`JobStore`] adapter for isolated unit testing.
#[derive(Default, Clone)]
pub struct InMemoryJobStore {
    jobs: Arc<RwLock<HashMap<Uuid, JobRecord>>>,
    runs: Arc<RwLock<Vec<JobRunRecord>>>,
}

#[async_trait]
impl JobStore for InMemoryJobStore {
    async fn create(&self, spec: JobSpec) -> AppResult<JobRecord> {
        let now = Utc::now();
        let next_run = spec.schedule.next_run_after(now)?;
        let rec = JobRecord {
            id: Uuid::now_v7(),
            name: spec.name,
            kind: spec.kind,
            status: JobStatus::Pending,
            schedule: spec.schedule,
            payload: spec.payload,
            progress_pct: 0,
            progress_message: String::new(),
            attempts: 0,
            max_attempts: spec.max_attempts.max(1),
            cancel_requested: false,
            last_error: None,
            next_run_at: Some(next_run),
            last_run_at: None,
            created_at: now,
            updated_at: now,
        };
        self.jobs.write().await.insert(rec.id, rec.clone());
        Ok(rec)
    }

    async fn get(&self, id: Uuid) -> AppResult<Option<JobRecord>> {
        Ok(self.jobs.read().await.get(&id).cloned())
    }

    async fn list(&self, limit: u64) -> AppResult<Vec<JobRecord>> {
        let mut items: Vec<JobRecord> = self.jobs.read().await.values().cloned().collect();
        items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        items.truncate(usize::try_from(limit).unwrap_or(50));
        Ok(items)
    }

    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        kinds: &[String],
        limit: u64,
    ) -> AppResult<Vec<JobRecord>> {
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        let mut guard = self.jobs.write().await;
        let max = usize::try_from(limit).unwrap_or(10);
        let mut claimed = Vec::new();
        for job in guard.values_mut() {
            if claimed.len() >= max {
                break;
            }
            if job.status == JobStatus::Pending
                && !job.cancel_requested
                && kinds.iter().any(|k| k == &job.kind)
                && job.next_run_at.is_some_and(|ts| ts <= now)
            {
                job.status = JobStatus::Running;
                job.last_run_at = Some(now);
                job.updated_at = now;
                claimed.push(job.clone());
            }
        }
        Ok(claimed)
    }

    async fn update_progress(&self, id: Uuid, pct: i16, message: &str) -> AppResult<()> {
        if let Some(job) = self.jobs.write().await.get_mut(&id) {
            job.progress_pct = pct;
            job.progress_message = message.to_string();
            job.updated_at = Utc::now();
        }
        Ok(())
    }

    async fn touch_lease(&self, id: Uuid) -> AppResult<()> {
        if let Some(job) = self.jobs.write().await.get_mut(&id)
            && job.status == JobStatus::Running
        {
            job.updated_at = Utc::now();
        }
        Ok(())
    }

    async fn mark_completed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        output: serde_json::Value,
        next_run: Option<DateTime<Utc>>,
    ) -> AppResult<()> {
        let now = Utc::now();
        let mut live_cancelled = false;
        if let Some(j) = self.jobs.write().await.get_mut(&job.id) {
            live_cancelled = j.cancel_requested;
            j.status = if live_cancelled {
                JobStatus::Cancelled
            } else if next_run.is_some() {
                JobStatus::Pending
            } else {
                JobStatus::Succeeded
            };
            j.attempts = if !live_cancelled && next_run.is_some() {
                0
            } else {
                j.attempts + 1
            };
            j.last_error = None;
            j.progress_pct = 100;
            j.progress_message = if live_cancelled {
                "cancelled".to_string()
            } else {
                "completed".to_string()
            };
            j.next_run_at = if live_cancelled { None } else { next_run };
            j.updated_at = now;
        }
        if let Some(r) = self.runs.write().await.iter_mut().find(|r| r.id == run_id) {
            r.status = if live_cancelled {
                JobStatus::Cancelled
            } else {
                JobStatus::Succeeded
            };
            r.output = output;
            r.finished_at = Some(now);
        }
        Ok(())
    }

    async fn mark_failed(
        &self,
        job: &JobRecord,
        run_id: Uuid,
        error: &str,
        retry_at: Option<DateTime<Utc>>,
    ) -> AppResult<()> {
        let now = Utc::now();
        let mut live_cancelled = false;
        if let Some(j) = self.jobs.write().await.get_mut(&job.id) {
            live_cancelled = j.cancel_requested;
            let reset_for_next_cadence = !live_cancelled
                && retry_at.is_some()
                && !matches!(j.schedule, JobSchedule::Once)
                && j.attempts + 1 >= j.max_attempts;
            j.attempts = if reset_for_next_cadence {
                0
            } else {
                j.attempts + 1
            };
            j.last_error = Some(error.to_string());
            j.status = if live_cancelled {
                JobStatus::Cancelled
            } else if retry_at.is_some() {
                JobStatus::Pending
            } else {
                JobStatus::Failed
            };
            j.next_run_at = if live_cancelled { None } else { retry_at };
            j.updated_at = now;
        }
        if let Some(r) = self.runs.write().await.iter_mut().find(|r| r.id == run_id) {
            r.status = if live_cancelled {
                JobStatus::Cancelled
            } else {
                JobStatus::Failed
            };
            r.error_message = Some(error.to_string());
            r.finished_at = Some(now);
        }
        Ok(())
    }

    async fn request_cancel(&self, id: Uuid) -> AppResult<bool> {
        let mut guard = self.jobs.write().await;
        if let Some(job) = guard.get_mut(&id)
            && matches!(job.status, JobStatus::Pending | JobStatus::Running)
        {
            job.cancel_requested = true;
            if job.status == JobStatus::Pending {
                job.status = JobStatus::Cancelled;
                job.next_run_at = None;
            }
            job.updated_at = Utc::now();
            return Ok(true);
        }
        Ok(false)
    }

    async fn recover_stale_running(&self, stale_before: DateTime<Utc>) -> AppResult<u64> {
        let mut guard = self.jobs.write().await;
        let mut recovered = 0_u64;
        let mut recovered_ids = Vec::new();
        let now = Utc::now();
        for job in guard.values_mut() {
            if job.status == JobStatus::Running && job.updated_at < stale_before {
                job.attempts += 1;
                job.last_error =
                    Some("recovered stale running job after worker restart".to_string());
                if job.cancel_requested {
                    job.status = JobStatus::Cancelled;
                    job.next_run_at = None;
                } else if !matches!(job.schedule, JobSchedule::Once) {
                    if job.attempts >= job.max_attempts {
                        job.attempts = 0;
                    }
                    job.status = JobStatus::Pending;
                    job.next_run_at = Some(now);
                } else if job.attempts < job.max_attempts {
                    job.status = JobStatus::Pending;
                    job.next_run_at = Some(now);
                } else {
                    job.status = JobStatus::Failed;
                    job.next_run_at = None;
                }
                job.updated_at = now;
                recovered_ids.push(job.id);
                recovered += 1;
            }
        }
        drop(guard);
        if !recovered_ids.is_empty() {
            let mut runs = self.runs.write().await;
            for r in runs.iter_mut() {
                if r.status == JobStatus::Running && recovered_ids.contains(&r.job_id) {
                    r.status = JobStatus::Failed;
                    r.error_message =
                        Some("recovered stale running lease after worker restart".to_string());
                    r.finished_at = Some(now);
                }
            }
        }
        Ok(recovered)
    }

    async fn start_run(&self, job_id: Uuid, attempt: i32) -> AppResult<Uuid> {
        let id = Uuid::now_v7();
        self.runs.write().await.push(JobRunRecord {
            id,
            job_id,
            status: JobStatus::Running,
            attempt,
            output: serde_json::json!({}),
            error_message: None,
            started_at: Utc::now(),
            finished_at: None,
        });
        Ok(id)
    }

    async fn list_runs(&self, job_id: Uuid, limit: u64) -> AppResult<Vec<JobRunRecord>> {
        let mut out: Vec<JobRunRecord> = self
            .runs
            .read()
            .await
            .iter()
            .filter(|r| r.job_id == job_id)
            .cloned()
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        out.truncate(usize::try_from(limit).unwrap_or(20));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHandler;

    #[async_trait]
    impl JobHandler for DummyHandler {
        fn kind(&self) -> &str {
            "demo.echo"
        }

        async fn execute(
            &self,
            ctx: JobContext,
            payload: serde_json::Value,
        ) -> AppResult<serde_json::Value> {
            ctx.report_progress(50, "halfway").await?;
            Ok(serde_json::json!({ "echo": payload }))
        }
    }

    #[tokio::test]
    async fn engine_enqueues_and_executes_once_job() {
        let store = Arc::new(InMemoryJobStore::default());
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(DummyHandler));
        let engine = JobEngine::new(store.clone(), Arc::new(registry), AsyncTaskPool::new(4));

        let job = engine
            .enqueue(JobSpec {
                name: "test-echo".into(),
                kind: "demo.echo".into(),
                schedule: JobSchedule::Once,
                payload: serde_json::json!({"hello": "world"}),
                max_attempts: 2,
            })
            .await
            .expect("enqueue succeeds");

        assert_eq!(engine.poll_once(10).await.ok(), Some(1));
        tokio::time::sleep(Duration::from_millis(50)).await;

        let updated = engine.get(job.id).await.ok().flatten().expect("job exists");
        assert_eq!(updated.status, JobStatus::Succeeded);
        assert_eq!(updated.progress_pct, 100);
        let runs = engine.runs(job.id, 5).await.expect("runs query succeeds");
        assert_eq!(runs.len(), 1);
    }

    #[test]
    fn cron_and_interval_schedules_validate() {
        let now = Utc::now();
        let next = JobSchedule::Cron {
            expression: "0 */5 * * * *".into(),
        }
        .next_run_after(now)
        .expect("valid cron");
        assert!(next > now);
        assert!(
            JobSchedule::Interval { seconds: 0 }
                .next_run_after(now)
                .is_err()
        );
    }

    #[tokio::test]
    async fn recovers_stale_running_jobs_and_shuts_down_cleanly() {
        let store = Arc::new(InMemoryJobStore::default());
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(DummyHandler));
        let engine = JobEngine::new(store.clone(), Arc::new(registry), AsyncTaskPool::new(2));

        let job = engine
            .enqueue(JobSpec {
                name: "stale-test".into(),
                kind: "demo.echo".into(),
                schedule: JobSchedule::Once,
                payload: serde_json::json!({}),
                max_attempts: 3,
            })
            .await
            .expect("enqueue");

        // Simulate crash mid-run with stale timestamp
        {
            let mut guard = store.jobs.write().await;
            if let Some(j) = guard.get_mut(&job.id) {
                j.status = JobStatus::Running;
                j.updated_at = Utc::now() - ChronoDuration::seconds(600);
            }
        }

        let (tx, rx) = tokio::sync::watch::channel(false);
        let handle = engine.clone().spawn_scheduler(
            Duration::from_millis(20),
            5,
            Duration::from_secs(60),
            rx,
        );
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = tx.send(true);
        assert!(handle.await.is_ok());

        let recovered = engine.get(job.id).await.ok().flatten().expect("exists");
        assert_eq!(recovered.status, JobStatus::Succeeded);
    }

    #[tokio::test]
    async fn mid_run_cancellation_is_not_overwritten_or_retried() {
        struct SlowCancelHandler;
        #[async_trait]
        impl JobHandler for SlowCancelHandler {
            fn kind(&self) -> &str {
                "demo.slow_fail"
            }
            async fn execute(
                &self,
                _ctx: JobContext,
                _payload: serde_json::Value,
            ) -> AppResult<serde_json::Value> {
                tokio::time::sleep(Duration::from_millis(60)).await;
                Err(AppError::Unavailable("transient".into()))
            }
        }

        let store = Arc::new(InMemoryJobStore::default());
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(SlowCancelHandler));
        let engine = JobEngine::new(store.clone(), Arc::new(registry), AsyncTaskPool::new(2));
        let job = engine
            .enqueue(JobSpec {
                name: "cancel-race".into(),
                kind: "demo.slow_fail".into(),
                schedule: JobSchedule::Interval { seconds: 60 },
                payload: serde_json::json!({}),
                max_attempts: 5,
            })
            .await
            .expect("enqueue");

        {
            let mut guard = store.jobs.write().await;
            if let Some(j) = guard.get_mut(&job.id) {
                j.next_run_at = Some(Utc::now() - ChronoDuration::seconds(1));
            }
        }
        assert_eq!(engine.poll_once(1).await.ok(), Some(1));
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(engine.cancel(job.id).await.ok(), Some(true));
        tokio::time::sleep(Duration::from_millis(90)).await;

        let final_job = engine.get(job.id).await.ok().flatten().expect("exists");
        assert_eq!(final_job.status, JobStatus::Cancelled);
        assert!(final_job.next_run_at.is_none());
    }

    #[tokio::test]
    async fn recurring_job_resets_attempts_on_cadence_reschedule_and_stale_recovery() {
        let store = Arc::new(InMemoryJobStore::default());
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(DummyHandler));
        let engine = JobEngine::new(store.clone(), Arc::new(registry), AsyncTaskPool::new(2));

        let job = engine
            .enqueue(JobSpec {
                name: "recurring-resilient".into(),
                kind: "demo.echo".into(),
                schedule: JobSchedule::Interval { seconds: 300 },
                payload: serde_json::json!({}),
                max_attempts: 2,
            })
            .await
            .expect("enqueue");

        // Exhausting retries on a recurring job resets attempts to 0 for next cadence.
        {
            let mut guard = store.jobs.write().await;
            let j = guard.get_mut(&job.id).expect("job exists");
            j.attempts = 1;
        }
        let current = store.get(job.id).await.expect("get").expect("exists");
        let run_id = store.start_run(job.id, 2).await.expect("start_run");
        let next_cadence = Utc::now() + ChronoDuration::seconds(300);
        store
            .mark_failed(&current, run_id, "transient failure", Some(next_cadence))
            .await
            .expect("mark_failed");
        let after_fail = store.get(job.id).await.expect("get").expect("exists");
        assert_eq!(after_fail.status, JobStatus::Pending);
        assert_eq!(after_fail.attempts, 0);
        assert!(after_fail.next_run_at.is_some());

        // Stale recovery never permanently kills a recurring job even at max_attempts.
        {
            let mut guard = store.jobs.write().await;
            let j = guard.get_mut(&job.id).expect("job exists");
            j.status = JobStatus::Running;
            j.attempts = 2;
            j.updated_at = Utc::now() - ChronoDuration::seconds(600);
        }
        let recovered = store
            .recover_stale_running(Utc::now() - ChronoDuration::seconds(60))
            .await
            .expect("recover_stale_running");
        assert_eq!(recovered, 1);
        let after_recover = store.get(job.id).await.expect("get").expect("exists");
        assert_eq!(after_recover.status, JobStatus::Pending);
        assert_eq!(after_recover.attempts, 0);
        assert!(after_recover.next_run_at.is_some());
    }

    #[tokio::test]
    async fn touch_lease_refreshes_updated_at_without_clobbering_progress() {
        let store = Arc::new(InMemoryJobStore::default());
        let job = store
            .create(JobSpec {
                name: "lease-test".into(),
                kind: "demo.echo".into(),
                schedule: JobSchedule::Once,
                payload: serde_json::json!({}),
                max_attempts: 1,
            })
            .await
            .expect("create");
        let old_ts = Utc::now() - ChronoDuration::seconds(120);
        {
            let mut guard = store.jobs.write().await;
            let j = guard.get_mut(&job.id).expect("exists");
            j.status = JobStatus::Running;
            j.progress_pct = 73;
            j.progress_message = "almost done".to_string();
            j.updated_at = old_ts;
        }
        store.touch_lease(job.id).await.expect("touch_lease");
        let after = store.get(job.id).await.expect("get").expect("exists");
        assert!(after.updated_at > old_ts);
        assert_eq!(after.progress_pct, 73);
        assert_eq!(after.progress_message, "almost done");
    }
}
