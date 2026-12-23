//! `event-worker`: NATS JetStream consumer with bounded batched [`WritePool`] persistence.

use app_config::AppConfig;
use app_db::{TelemetryRow, insert_telemetry_batch};
use app_events::{EventEnvelope, JetStreamPublisher, subjects};
use app_http::render_metrics;
use app_pools::{DbPool, QueuePool, WritePool};
use axum::{Router, routing::get};
use chrono::Utc;
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use uuid::Uuid;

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

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("shutdown signal received for event-worker");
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
                                tracing::warn!(error = %err, subject = %msg.subject, "malformed event payload");
                                TelemetryRow {
                                    id: Uuid::now_v7(),
                                    event_name: msg.subject.to_string(),
                                    service: service_name.clone(),
                                    value: 0.0,
                                    tags: serde_json::json!({ "parse_error": true }),
                                    recorded_at: Utc::now(),
                                }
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
