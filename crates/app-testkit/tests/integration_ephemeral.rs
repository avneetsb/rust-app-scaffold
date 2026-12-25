//! Real-container integration tests against ephemeral `compose.test.yaml` stack.
//!
//! Marked `#[ignore]` so default offline `cargo test --workspace` stays fast; run via:
//! `./scripts/run-integration-tests.sh`

use app_cache::{CacheStore, PooledRedisCache, get_or_load_json, jittered_ttl};
use app_config::AppConfig;
use app_core::{AppError, PageRequest};
use app_db::{ItemEmbeddingRepository, ItemRepository};
use app_events::{EventPublisher, JetStreamPublisher, publish_event};
use app_jobs::{JobSchedule, JobSpec, JobStatus, JobStore, SeaOrmJobStore};
use app_migrations::Migrator;
use app_pools::{DbPool, QueuePool, RedisPool};
use app_resilience::check_or_store_idempotency;
use chrono::Utc;
use futures::StreamExt;
use sea_orm_migration::MigratorTrait;
use std::time::Duration;
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires ephemeral compose.test.yaml stack"]
async fn migrations_up_down_up_are_reversible() {
    let cfg = AppConfig::from_env().expect("load config");
    let db = DbPool::connect(&cfg).await.expect("connect db");

    Migrator::up(db.conn(), None).await.expect("up 1");
    Migrator::down(db.conn(), None).await.expect("down all");
    Migrator::up(db.conn(), None).await.expect("up 2");
}

#[tokio::test]
#[ignore = "requires ephemeral compose.test.yaml stack"]
async fn postgres_items_pgvector_and_job_mid_run_cancel_tx() {
    let cfg = AppConfig::from_env().expect("load config");
    let db = DbPool::connect(&cfg).await.expect("connect db");
    Migrator::up(db.conn(), None).await.expect("migrate up");

    // Items CRUD
    let items = ItemRepository::new(db.clone());
    let created = items
        .create("it-item".into(), "initial".into(), serde_json::json!({}))
        .await
        .expect("create item");
    let updated = items
        .update(
            created.id,
            "it-item-upd".into(),
            "updated".into(),
            serde_json::json!({ "ok": true }),
        )
        .await
        .expect("update item")
        .expect("exists");
    assert_eq!(updated.name, "it-item-upd");
    let page = items
        .list(PageRequest {
            page: 1,
            per_page: 10,
        })
        .await
        .expect("list items");
    assert!(page.total >= 1);

    // pgvector upsert & cosine search
    let vec_repo = ItemEmbeddingRepository::new(db.clone());
    let emb = vec![
        1.0_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    vec_repo
        .upsert(created.id, "it-model-v1", &emb)
        .await
        .expect("upsert embedding");
    let hits = vec_repo
        .search_similar("it-model-v1", &emb, 5)
        .await
        .expect("search similar");
    assert!(hits.iter().any(|h| h.item_id == created.id));

    assert!(items.delete(created.id).await.expect("delete item"));

    // Mid-run cancellation must not be overwritten or retried inside Postgres tx.
    let jobs = SeaOrmJobStore::new(db);
    let job = jobs
        .create(JobSpec {
            name: "it-cancel-race".into(),
            kind: "demo.long_task".into(),
            schedule: JobSchedule::Once,
            payload: serde_json::json!({}),
            max_attempts: 5,
        })
        .await
        .expect("create job");
    let claimed = jobs
        .claim_due(
            Utc::now() + chrono::Duration::seconds(5),
            &["demo.long_task".to_string()],
            10,
        )
        .await
        .expect("claim due");
    let mine = claimed
        .into_iter()
        .find(|j| j.id == job.id)
        .expect("claimed my job");
    let run_id = jobs.start_run(mine.id, 1).await.expect("start run");
    assert!(jobs.request_cancel(mine.id).await.expect("cancel"));
    jobs.mark_failed(&mine, run_id, "transient error", Some(Utc::now()))
        .await
        .expect("mark_failed tx");
    let after = jobs
        .get(mine.id)
        .await
        .expect("get after")
        .expect("job exists");
    assert_eq!(after.status, JobStatus::Cancelled);
    assert!(after.next_run_at.is_none());
}

#[tokio::test]
#[ignore = "requires ephemeral compose.test.yaml stack"]
async fn valkey_pooled_cache_and_idempotency_round_trip() {
    let cfg = AppConfig::from_env().expect("load config");
    let redis = RedisPool::connect(&cfg).expect("connect redis");
    let cache = PooledRedisCache::new(redis, "it-test".to_string());
    cache.ping().await.expect("redis ping");

    let key = format!("it:{}", Uuid::now_v7());
    let val = get_or_load_json(&cache, &key, jittered_ttl(30), || async {
        Ok(serde_json::json!({ "v": 42 }))
    })
    .await
    .expect("load json");
    assert_eq!(val["v"], 42);
    cache.del(&key).await.expect("delete cache key");

    let idem_key = format!("it-idem:{}", Uuid::now_v7());
    assert!(
        check_or_store_idempotency(&cache, &idem_key, "{\"ok\":true}", 30)
            .await
            .expect("first idem")
            .is_none()
    );
    assert_eq!(
        check_or_store_idempotency(&cache, &idem_key, "{\"ok\":false}", 30)
            .await
            .expect("replay idem")
            .as_deref(),
        Some("{\"ok\":true}")
    );
}

#[tokio::test]
#[ignore = "requires ephemeral compose.test.yaml stack"]
async fn nats_jetstream_stream_publish_and_consume() {
    let cfg = AppConfig::from_env().expect("load config");
    let queue = QueuePool::connect(&cfg).await.expect("connect nats");
    let publisher = JetStreamPublisher::new(queue.clone());
    assert!(publisher.is_healthy());
    publisher.ensure_stream("APP_EVENTS").await.expect("stream");

    let marker = Uuid::now_v7().to_string();
    publish_event(
        &publisher,
        "events.it.ping",
        Uuid::now_v7(),
        serde_json::json!({ "marker": marker }),
    )
    .await
    .expect("publish event");

    let consumer = publisher
        .ensure_pull_consumer("APP_EVENTS", "it-consumer", "events.it.ping")
        .await
        .expect("consumer");
    let mut batch = consumer
        .fetch()
        .max_messages(10)
        .expires(Duration::from_secs(3))
        .messages()
        .await
        .expect("fetch");
    let mut saw_marker = false;
    while let Some(Ok(msg)) = batch.next().await {
        let body = String::from_utf8_lossy(&msg.payload);
        if body.contains(&marker) {
            saw_marker = true;
        }
        msg.ack()
            .await
            .map_err(|e| AppError::Queue(e.to_string()))
            .expect("ack");
    }
    assert!(saw_marker, "expected published JetStream marker");
}
