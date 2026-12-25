//! Pooled NATS JetStream event/queue bus with envelopes, retries, and DLQ naming.

use app_core::{AppError, AppResult};
use app_pools::{
    QueuePool,
    async_nats::jetstream::{self, consumer::PullConsumer, stream},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use uuid::Uuid;

/// Maximum retained JetStream bytes per stream (512 MiB) to prevent unbounded disk exhaustion.
pub const DEFAULT_STREAM_MAX_BYTES: i64 = 512 * 1024 * 1024;
/// Maximum retained JetStream messages per stream.
pub const DEFAULT_STREAM_MAX_MSGS: i64 = 1_000_000;
/// Maximum retained JetStream message age (7 days).
pub const DEFAULT_STREAM_MAX_AGE: Duration = Duration::from_secs(7 * 86_400);
/// Default publish/ack timeout against JetStream.
pub const DEFAULT_PUBLISH_TIMEOUT: Duration = Duration::from_secs(10);

/// Standard subject hierarchy for platform events.
pub mod subjects {
    /// Prefix for all domain events captured by JetStream.
    pub const ALL_EVENTS: &str = "events.>";
    /// Emitted when a new item is persisted.
    pub const ITEM_CREATED: &str = "events.items.created";
    /// Emitted when an ML flow job is requested.
    pub const ML_JOB_REQUESTED: &str = "events.ml.requested";
    /// Dead-letter subject builder.
    #[must_use]
    pub fn dead_letter(subject: &str) -> String {
        format!("dlq.{subject}")
    }
}

/// Typed, traceable event envelope carried over NATS JetStream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope<T> {
    /// Unique event ID (UUIDv7).
    pub event_id: Uuid,
    /// Logical event type / subject.
    pub event_type: String,
    /// Correlation ID propagated from the originating request.
    pub correlation_id: Uuid,
    /// Optional W3C `traceparent` header for cross-service distributed trace correlation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traceparent: Option<String>,
    /// Optional originating service name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// UTC emission timestamp.
    pub occurred_at: DateTime<Utc>,
    /// Strongly-typed event payload.
    pub payload: T,
}

impl<T> EventEnvelope<T> {
    /// Construct a new envelope with a fresh UUIDv7 event ID.
    #[must_use]
    pub fn new(event_type: impl Into<String>, correlation_id: Uuid, payload: T) -> Self {
        Self {
            event_id: Uuid::now_v7(),
            event_type: event_type.into(),
            correlation_id,
            traceparent: None,
            source: None,
            occurred_at: Utc::now(),
            payload,
        }
    }

    /// Attach a W3C `traceparent` context string.
    #[must_use]
    pub fn with_traceparent(mut self, traceparent: Option<String>) -> Self {
        self.traceparent = traceparent;
        self
    }

    /// Attach the originating service name.
    #[must_use]
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }
}

/// Abstraction over event publication for decoupled testing.
#[async_trait]
pub trait EventPublisher: Send + Sync {
    /// Publish a serialized JSON event payload to a subject.
    async fn publish_raw(&self, subject: &str, payload: Vec<u8>) -> AppResult<()>;

    /// Readiness check.
    fn is_healthy(&self) -> bool;
}

/// Publish a typed [`EventEnvelope`] via any [`EventPublisher`].
pub async fn publish_event<T: Serialize + Sync>(
    publisher: &dyn EventPublisher,
    subject: &str,
    correlation_id: Uuid,
    payload: T,
) -> AppResult<Uuid> {
    let envelope = EventEnvelope::new(subject, correlation_id, payload);
    let event_id = envelope.event_id;
    let bytes = serde_json::to_vec(&envelope)
        .map_err(|e| AppError::Queue(format!("event serialize failed: {e}")))?;
    publisher.publish_raw(subject, bytes).await?;
    Ok(event_id)
}

/// Production JetStream publisher backed by the enforced [`QueuePool`].
#[derive(Clone)]
pub struct JetStreamPublisher {
    pool: QueuePool,
}

impl JetStreamPublisher {
    /// Create a publisher wrapping [`QueuePool`].
    #[must_use]
    pub fn new(pool: QueuePool) -> Self {
        Self { pool }
    }

    /// Idempotently ensure the primary JetStream stream exists with bounded retention.
    pub async fn ensure_stream(&self, stream_name: &str) -> AppResult<stream::Stream> {
        let js = self.pool.jetstream();
        js.get_or_create_stream(stream::Config {
            name: stream_name.to_string(),
            subjects: vec![subjects::ALL_EVENTS.to_string(), "dlq.>".to_string()],
            max_bytes: DEFAULT_STREAM_MAX_BYTES,
            max_messages: DEFAULT_STREAM_MAX_MSGS,
            max_age: DEFAULT_STREAM_MAX_AGE,
            ..Default::default()
        })
        .await
        .map_err(|e| AppError::Queue(format!("ensure stream '{stream_name}' failed: {e}")))
    }

    /// Idempotently ensure a durable pull consumer exists on `stream_name`.
    pub async fn ensure_pull_consumer(
        &self,
        stream_name: &str,
        consumer_name: &str,
        filter_subject: &str,
    ) -> AppResult<PullConsumer> {
        let stream = self.ensure_stream(stream_name).await?;
        stream
            .get_or_create_consumer(
                consumer_name,
                jetstream::consumer::pull::Config {
                    durable_name: Some(consumer_name.to_string()),
                    filter_subject: filter_subject.to_string(),
                    max_deliver: 5,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| AppError::Queue(format!("ensure consumer '{consumer_name}' failed: {e}")))
    }
}

#[async_trait]
impl EventPublisher for JetStreamPublisher {
    async fn publish_raw(&self, subject: &str, payload: Vec<u8>) -> AppResult<()> {
        let js = self.pool.jetstream();
        let ack = tokio::time::timeout(
            DEFAULT_PUBLISH_TIMEOUT,
            js.publish(subject.to_string(), payload.into()),
        )
        .await
        .map_err(|_| AppError::Queue(format!("jetstream publish timed out on '{subject}'")))?
        .map_err(|e| AppError::Queue(format!("jetstream publish failed: {e}")))?;
        tokio::time::timeout(DEFAULT_PUBLISH_TIMEOUT, ack)
            .await
            .map_err(|_| AppError::Queue(format!("jetstream ack timed out on '{subject}'")))?
            .map_err(|e| AppError::Queue(format!("jetstream ack failed: {e}")))?;
        tracing::debug!(subject, "event published to jetstream");
        Ok(())
    }

    fn is_healthy(&self) -> bool {
        self.pool.is_healthy()
    }
}

/// Thread-safe storage for captured `(subject, payload)` events in tests.
pub type RecordedEvents = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Recording publisher used by unit tests.
#[derive(Default, Clone)]
pub struct RecordingPublisher {
    /// Captured `(subject, payload)` tuples.
    pub events: RecordedEvents,
}

#[async_trait]
impl EventPublisher for RecordingPublisher {
    async fn publish_raw(&self, subject: &str, payload: Vec<u8>) -> AppResult<()> {
        self.events
            .lock()
            .await
            .push((subject.to_string(), payload));
        Ok(())
    }

    fn is_healthy(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_event_records_valid_envelope() {
        let pub_mock = RecordingPublisher::default();
        let corr = Uuid::now_v7();
        let id = publish_event(
            &pub_mock,
            subjects::ITEM_CREATED,
            corr,
            serde_json::json!({"ok": true}),
        )
        .await
        .expect("publish succeeds");
        let events = pub_mock.events.lock().await;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, subjects::ITEM_CREATED);
        let decoded: EventEnvelope<serde_json::Value> =
            serde_json::from_slice(&events[0].1).expect("valid json envelope");
        assert_eq!(decoded.event_id, id);
        assert_eq!(decoded.correlation_id, corr);
    }

    #[test]
    fn dlq_subject_uses_dlq_prefix() {
        assert_eq!(
            subjects::dead_letter("events.items.created"),
            "dlq.events.items.created"
        );
    }
}
