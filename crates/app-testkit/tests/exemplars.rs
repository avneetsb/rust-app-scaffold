//! Compile-tested golden exemplars proving every pattern shown in `docs/exemplars/*.md`
//! stays 100% synchronized with live workspace trait signatures.

use app_cache::{CacheStore, InMemoryCache, get_or_load_json, jittered_ttl};
use app_core::AppResult;
use app_jobs::{
    InMemoryJobStore, JobContext, JobEngine, JobHandler, JobRegistry, JobSchedule, JobSpec,
    JobStatus,
};
use app_notify::{Notification, Notifier, NotifySeverity, RecordingNotifier};
use app_pools::AsyncTaskPool;
use app_resilience::{BreakerState, CircuitBreaker, RateLimiter, check_or_store_idempotency};
use app_storage::{BlobStore, InMemoryBlobStore};
use async_trait::async_trait;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn exemplar_hexagonal_storage_and_cached_loader() {
    let store: Arc<dyn BlobStore> = Arc::new(InMemoryBlobStore::default());
    store
        .put("reports/q1.txt", b"ok".to_vec())
        .await
        .expect("put ok");
    assert_eq!(
        store.get("reports/q1.txt").await.expect("get ok"),
        Some(b"ok".to_vec())
    );

    let cache: Arc<dyn CacheStore> = Arc::new(InMemoryCache::default());
    let loaded = get_or_load_json(cache.as_ref(), "report:q1", jittered_ttl(60), || async {
        Ok(serde_json::json!({ "status": "ready" }))
    })
    .await
    .expect("cache loader ok");
    assert_eq!(loaded["status"], "ready");
}

#[tokio::test]
async fn exemplar_background_job_with_cancellation_check() {
    struct SummaryHandler;

    #[async_trait]
    impl JobHandler for SummaryHandler {
        fn kind(&self) -> &str {
            "exemplar.summary"
        }

        async fn execute(
            &self,
            ctx: JobContext,
            payload: serde_json::Value,
        ) -> AppResult<serde_json::Value> {
            if ctx.is_cancelled().await? {
                return Ok(serde_json::json!({ "cancelled": true }));
            }
            ctx.report_progress(100, "done").await?;
            Ok(serde_json::json!({ "echo": payload }))
        }
    }

    let store = Arc::new(InMemoryJobStore::default());
    let mut registry = JobRegistry::new();
    registry.register(Arc::new(SummaryHandler));
    let engine = JobEngine::new(store, Arc::new(registry), AsyncTaskPool::new(2));
    let job = engine
        .enqueue(JobSpec {
            name: "summary".into(),
            kind: "exemplar.summary".into(),
            schedule: JobSchedule::Once,
            payload: serde_json::json!({ "scope": "daily" }),
            max_attempts: 2,
        })
        .await
        .expect("enqueue ok");
    assert_eq!(engine.poll_once(1).await.ok(), Some(1));
    tokio::time::sleep(Duration::from_millis(40)).await;
    let final_rec = engine.get(job.id).await.expect("get ok").expect("exists");
    assert_eq!(final_rec.status, JobStatus::Succeeded);
}

#[tokio::test]
async fn exemplar_resilience_rate_limit_breaker_and_idempotency() {
    let limiter = RateLimiter::new(2, Duration::from_secs(60));
    assert_eq!(limiter.check_with_remaining("user-1").await.ok(), Some(1));
    assert_eq!(limiter.check_with_remaining("user-1").await.ok(), Some(0));
    assert!(limiter.check_with_remaining("user-1").await.is_err());

    let breaker = CircuitBreaker::new(1, Duration::from_secs(30));
    assert!(breaker.allow().await.is_ok());
    breaker.record_failure().await;
    assert_eq!(breaker.state().await, BreakerState::Open);
    assert!(breaker.allow().await.is_err());

    let cache = InMemoryCache::default();
    let first = check_or_store_idempotency(&cache, "order-1", "{\"ok\":true}", 60)
        .await
        .expect("first ok");
    assert!(first.is_none());
    let replay = check_or_store_idempotency(&cache, "order-1", "{\"ok\":false}", 60)
        .await
        .expect("replay ok");
    assert_eq!(replay.as_deref(), Some("{\"ok\":true}"));
}

#[tokio::test]
async fn exemplar_notification_adapter() {
    let notifier = RecordingNotifier::default();
    notifier
        .send(&Notification {
            title: "Build Complete".into(),
            message: "All checks green".into(),
            severity: NotifySeverity::Info,
        })
        .await
        .expect("send ok");
    assert_eq!(notifier.sent.lock().await.len(), 1);
}
