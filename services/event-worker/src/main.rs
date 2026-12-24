//! `event-worker`: NATS JetStream consumer with bounded batched [`WritePool`] persistence.

use app_config::AppConfig;
use app_db::{TelemetryRow, insert_telemetry_batch};
use app_events::{EventEnvelope, EventPublisher, JetStreamPublisher, subjects};
use app_http::render_metrics;
use app_pools::{DbPool, QueuePool, WritePool};
use axum::{Router, routing::get};
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Arc::new(AppConfig::from_env()?);
    let service_name = if config.service_name == "app" {
        config.event_worker_name.clone()
    } else {
        config.service_name.clone()
    };
    let _log_guard = app_telemetry::init(&service_name, &config)?;

    let db = DbPool::connect(&config).await?;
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

    let db_for_writer = db.clone();
    let writer = WritePool::spawn(
        config.write_pool_channel_capacity,
        config.write_pool_batch_size,
        Duration::from_millis(config.write_pool_flush_interval_ms),
        move |batch: Vec<TelemetryRow>| {
            let db = db_for_writer.clone();
            async move {
                let count = insert_telemetry_batch(&db, &batch).await?;
                tracing::debug!(rows = count, "flushed telemetry write batch");
                Ok(())
            }
        },
    );

    let metrics_handle = _log_guard.metrics.clone();
    let metrics_addr = config.event_worker_metrics_bind.clone();
    tokio::spawn(async move {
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
            let _ = axum::serve(listener, app).await;
        }
    });

    let mut messages = consumer.messages().await?;
    tracing::info!(
        stream = %config.nats_stream_name,
        consumer = %config.nats_consumer_name,
        "event-worker consuming messages"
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
                                } else if let Err(ack_err) = msg.ack().await {
                                    tracing::warn!(error = %ack_err, "failed to ack malformed message after DLQ publish");
                                }
                                continue;
                            }
                        };

                        if let Err(err) = writer.submit(row, Duration::from_secs(2)).await {
                            tracing::error!(error = %err, "write pool submit failed; nacking message");
                            let _ = msg.ack_with(app_pools::async_nats::jetstream::AckKind::Nak(None)).await;
                        } else if let Err(err) = msg.ack().await {
                            tracing::warn!(error = %err, "failed to ack jetstream message");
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

    writer.shutdown().await?;
    Ok(())
}
