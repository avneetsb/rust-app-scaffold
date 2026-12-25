//! Inbound HMAC-SHA256 webhook verification (with replay protection) and retrying outbound
//! webhook delivery built strictly on [`app_pools::HttpClientPool`] and [`app_resilience::CircuitBreaker`].

use app_core::{AppError, AppResult, SecretString};
use app_pools::HttpClientPool;
use app_resilience::CircuitBreaker;
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use subtle::ConstantTimeEq;
use tokio::sync::Mutex;

type HmacSha256 = Hmac<Sha256>;

fn ct_eq_sha256(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    ha.ct_eq(&hb).into()
}

/// Compute a versioned HMAC-SHA256 webhook signature (`v1=<base64>`) over `"{timestamp_secs}.{body}"`.
pub fn sign_webhook_payload(
    secret: &SecretString,
    timestamp_secs: i64,
    body: &[u8],
) -> AppResult<String> {
    let mut mac = HmacSha256::new_from_slice(secret.expose().as_bytes())
        .map_err(|e| AppError::Internal(format!("webhook hmac init failed: {e}")))?;
    mac.update(timestamp_secs.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    Ok(format!("v1={}", BASE64.encode(mac.finalize().into_bytes())))
}

/// Verify an inbound webhook signature with constant-time comparison and replay-window check.
pub fn verify_webhook_signature(
    secret: &SecretString,
    timestamp_secs: i64,
    signature: &str,
    body: &[u8],
    max_skew_secs: i64,
) -> AppResult<()> {
    let now = Utc::now().timestamp();
    if (now - timestamp_secs).abs() > max_skew_secs.max(1) {
        return Err(AppError::Unauthorized(
            "webhook timestamp outside allowed replay window".to_string(),
        ));
    }
    let expected = sign_webhook_payload(secret, timestamp_secs, body)?;
    if !ct_eq_sha256(signature.trim(), &expected) {
        return Err(AppError::Unauthorized(
            "invalid webhook signature".to_string(),
        ));
    }
    Ok(())
}

/// Retry and backoff settings for outbound webhook deliveries.
#[derive(Debug, Clone, Copy)]
pub struct WebhookDeliveryConfig {
    /// Maximum total delivery attempts (including initial try).
    pub max_attempts: u32,
    /// Initial exponential backoff delay in milliseconds.
    pub initial_backoff_ms: u64,
}

impl Default for WebhookDeliveryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            initial_backoff_ms: 250,
        }
    }
}

/// Outcome report returned after attempting an outbound webhook delivery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookDeliveryReport {
    /// Whether the target acknowledged with a 2xx HTTP status.
    pub delivered: bool,
    /// Total attempts executed.
    pub attempts: u32,
    /// Last observed HTTP status code, if a response was received.
    pub status_code: Option<u16>,
    /// Last error detail when delivery failed.
    pub last_error: Option<String>,
}

/// Hexagonal port for outbound webhook dispatch.
#[async_trait]
pub trait WebhookDispatcher: Send + Sync {
    /// Deliver an event JSON payload to `url`.
    async fn dispatch(
        &self,
        url: &str,
        event: &str,
        payload: &serde_json::Value,
        secret: Option<&SecretString>,
    ) -> AppResult<WebhookDeliveryReport>;
}

/// Retrying, circuit-broken outbound webhook dispatcher backed by [`HttpClientPool`].
#[derive(Clone)]
pub struct PooledWebhookDispatcher {
    http: HttpClientPool,
    breaker: CircuitBreaker,
    cfg: WebhookDeliveryConfig,
}

impl PooledWebhookDispatcher {
    /// Create a dispatcher using the workspace [`HttpClientPool`].
    #[must_use]
    pub fn new(http: HttpClientPool, breaker: CircuitBreaker, cfg: WebhookDeliveryConfig) -> Self {
        Self { http, breaker, cfg }
    }
}

#[async_trait]
impl WebhookDispatcher for PooledWebhookDispatcher {
    async fn dispatch(
        &self,
        url: &str,
        event: &str,
        payload: &serde_json::Value,
        secret: Option<&SecretString>,
    ) -> AppResult<WebhookDeliveryReport> {
        self.breaker.allow().await?;
        let body = serde_json::to_vec(payload)
            .map_err(|e| AppError::Internal(format!("webhook encode failed: {e}")))?;
        let ts = Utc::now().timestamp();
        let sig = match secret {
            Some(s) => Some(sign_webhook_payload(s, ts, &body)?),
            None => None,
        };

        let max_attempts = self.cfg.max_attempts.max(1);
        let mut last_status = None;
        let mut last_error = None;

        for attempt in 1..=max_attempts {
            let mut req = self
                .http
                .client()
                .post(url)
                .header("Content-Type", "application/json")
                .header("X-Webhook-Event", event)
                .header("X-Webhook-Timestamp", ts.to_string());
            if let Some(ref s) = sig {
                req = req.header("X-Webhook-Signature", s);
            }
            match req.body(body.clone()).send().await {
                Ok(resp) if resp.status().is_success() => {
                    self.breaker.record_success().await;
                    return Ok(WebhookDeliveryReport {
                        delivered: true,
                        attempts: attempt,
                        status_code: Some(resp.status().as_u16()),
                        last_error: None,
                    });
                }
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    last_status = Some(code);
                    last_error = Some(format!("target returned HTTP {code}"));
                    // Never retry client errors (4xx); only retry 5xx.
                    if resp.status().is_client_error() {
                        break;
                    }
                }
                Err(err) => {
                    last_error = Some(err.to_string());
                }
            }
            if attempt < max_attempts {
                let shift = (attempt - 1).min(5);
                let delay_ms = self.cfg.initial_backoff_ms.saturating_mul(1_u64 << shift);
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
        }

        self.breaker.record_failure().await;
        tracing::warn!(url, event, attempts = max_attempts, error = ?last_error, "webhook delivery failed");
        Ok(WebhookDeliveryReport {
            delivered: false,
            attempts: max_attempts,
            status_code: last_status,
            last_error,
        })
    }
}

/// Captured delivery entry inside [`RecordingWebhookDispatcher`].
#[derive(Debug, Clone)]
pub struct RecordedDelivery {
    /// Target URL.
    pub url: String,
    /// Event topic.
    pub event: String,
    /// JSON payload body.
    pub payload: serde_json::Value,
}

/// Deterministic in-memory fake implementing [`WebhookDispatcher`] for tests.
#[derive(Default, Clone)]
pub struct RecordingWebhookDispatcher {
    /// Captured deliveries in invocation order.
    pub deliveries: Arc<Mutex<Vec<RecordedDelivery>>>,
}

#[async_trait]
impl WebhookDispatcher for RecordingWebhookDispatcher {
    async fn dispatch(
        &self,
        url: &str,
        event: &str,
        payload: &serde_json::Value,
        _secret: Option<&SecretString>,
    ) -> AppResult<WebhookDeliveryReport> {
        self.deliveries.lock().await.push(RecordedDelivery {
            url: url.to_string(),
            event: event.to_string(),
            payload: payload.clone(),
        });
        Ok(WebhookDeliveryReport {
            delivered: true,
            attempts: 1,
            status_code: Some(200),
            last_error: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_verifies_hmac_and_rejects_tampering_or_replay() {
        let secret = SecretString::new("whsec-test-key");
        let now = Utc::now().timestamp();
        let body = br#"{"event":"item.created"}"#;

        let sig = sign_webhook_payload(&secret, now, body).expect("sign ok");
        assert!(sig.starts_with("v1="));
        assert!(verify_webhook_signature(&secret, now, &sig, body, 300).is_ok());

        // Tampered payload
        assert!(
            verify_webhook_signature(&secret, now, &sig, br#"{"event":"tampered"}"#, 300).is_err()
        );

        // Expired timestamp
        let stale = now - 600;
        let stale_sig = sign_webhook_payload(&secret, stale, body).expect("stale sign ok");
        assert!(verify_webhook_signature(&secret, stale, &stale_sig, body, 300).is_err());
    }

    #[tokio::test]
    async fn recording_dispatcher_captures_deliveries() {
        let fake = RecordingWebhookDispatcher::default();
        let report = fake
            .dispatch(
                "https://example.invalid/hook",
                "item.created",
                &serde_json::json!({ "id": "123" }),
                None,
            )
            .await
            .expect("dispatch ok");
        assert!(report.delivered);
        assert_eq!(fake.deliveries.lock().await.len(), 1);
    }
}
