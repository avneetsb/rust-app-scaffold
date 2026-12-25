//! Personal notification port (`Notifier`) supporting `ntfy` push, HMAC-signed webhooks
//! (Discord/Telegram/Slack/custom), and structured log/test adapters via `HttpClientPool`.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_pools::HttpClientPool;
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::sync::Arc;
use tokio::sync::Mutex;

type HmacSha256 = Hmac<Sha256>;

/// Notification priority level.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotifySeverity {
    /// Informational message.
    Info,
    /// Actionable warning.
    Warning,
    /// Urgent failure alert.
    Critical,
}

/// Outbound personal notification payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    /// Short notification title.
    pub title: String,
    /// Human-readable body text.
    pub message: String,
    /// Severity level.
    pub severity: NotifySeverity,
}

/// Hexagonal port for delivering user notifications.
#[async_trait]
pub trait Notifier: Send + Sync {
    /// Deliver one notification.
    async fn send(&self, notification: &Notification) -> AppResult<()>;
}

/// Free OSS `ntfy` push notifier built strictly on [`HttpClientPool`].
#[derive(Clone)]
pub struct NtfyNotifier {
    http: HttpClientPool,
    topic_url: String,
}

impl NtfyNotifier {
    /// Create a notifier targeting an `ntfy` topic URL (e.g. `https://ntfy.sh/my-topic`).
    #[must_use]
    pub fn new(http: HttpClientPool, topic_url: impl Into<String>) -> Self {
        Self {
            http,
            topic_url: topic_url.into(),
        }
    }
}

#[async_trait]
impl Notifier for NtfyNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        let priority = match notification.severity {
            NotifySeverity::Info => "3",
            NotifySeverity::Warning => "4",
            NotifySeverity::Critical => "5",
        };
        let resp = self
            .http
            .client()
            .post(&self.topic_url)
            .header("Title", &notification.title)
            .header("Priority", priority)
            .body(notification.message.clone())
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("ntfy send failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "ntfy returned {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

/// HMAC-SHA256 signed JSON webhook notifier built on [`HttpClientPool`].
#[derive(Clone)]
pub struct WebhookNotifier {
    http: HttpClientPool,
    url: String,
    secret: Option<SecretString>,
}

impl WebhookNotifier {
    /// Create a signed webhook notifier.
    #[must_use]
    pub fn new(http: HttpClientPool, url: impl Into<String>, secret: Option<SecretString>) -> Self {
        Self {
            http,
            url: url.into(),
            secret,
        }
    }

    /// Compute a base64 HMAC-SHA256 signature for `body`.
    pub fn sign_body(secret: &SecretString, body: &[u8]) -> AppResult<String> {
        let mut mac = HmacSha256::new_from_slice(secret.expose().as_bytes())
            .map_err(|e| AppError::Internal(format!("webhook hmac init failed: {e}")))?;
        mac.update(body);
        Ok(STANDARD.encode(mac.finalize().into_bytes()))
    }
}

#[async_trait]
impl Notifier for WebhookNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        let body = serde_json::to_vec(notification)
            .map_err(|e| AppError::Internal(format!("notify serialize failed: {e}")))?;
        let mut req = self
            .http
            .client()
            .post(&self.url)
            .header("Content-Type", "application/json");
        if let Some(secret) = &self.secret {
            let sig = Self::sign_body(secret, &body)?;
            req = req.header("X-Signature-Sha256", sig);
        }
        let resp = req
            .body(body)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("webhook send failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "webhook returned {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

/// In-memory recording notifier for unit tests and offline dev.
#[derive(Default, Clone)]
pub struct RecordingNotifier {
    /// Captured notifications.
    pub sent: Arc<Mutex<Vec<Notification>>>,
}

#[async_trait]
impl Notifier for RecordingNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        tracing::info!(title = %notification.title, severity = ?notification.severity, "notification recorded");
        self.sent.lock().await.push(notification.clone());
        Ok(())
    }
}

/// Build the configured personal [`Notifier`] from [`AppConfig`], falling back to
/// [`RecordingNotifier`] when neither `NOTIFY_NTFY_URL` nor `NOTIFY_WEBHOOK_URL` is set.
#[must_use]
pub fn build_notifier(config: &AppConfig, http: HttpClientPool) -> Arc<dyn Notifier> {
    if let Some(url) = config.notify_ntfy_url.as_deref()
        && !url.trim().is_empty()
    {
        return Arc::new(NtfyNotifier::new(http, url.trim()));
    }
    if let Some(url) = config.notify_webhook_url.as_deref()
        && !url.trim().is_empty()
    {
        return Arc::new(WebhookNotifier::new(
            http,
            url.trim(),
            config.notify_webhook_secret.clone(),
        ));
    }
    Arc::new(RecordingNotifier::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn recording_notifier_and_hmac_signing_work() {
        let rec = RecordingNotifier::default();
        let n = Notification {
            title: "Backup done".into(),
            message: "Nightly snapshot succeeded".into(),
            severity: NotifySeverity::Info,
        };
        assert!(rec.send(&n).await.is_ok());
        assert_eq!(rec.sent.lock().await.len(), 1);
        let sig = WebhookNotifier::sign_body(&SecretString::new("top-secret"), b"hello")
            .expect("hmac signs");
        assert!(!sig.is_empty());
    }

    #[tokio::test]
    async fn build_notifier_selects_expected_adapter() {
        let mut cfg = AppConfig::from_env().expect("default config");
        let http = HttpClientPool::build(&cfg).expect("http pool");

        let fallback = build_notifier(&cfg, http.clone());
        assert!(
            fallback
                .send(&Notification {
                    title: "test".into(),
                    message: "noop".into(),
                    severity: NotifySeverity::Info,
                })
                .await
                .is_ok()
        );

        cfg.notify_ntfy_url = Some("https://ntfy.sh/test-topic".to_string());
        let _ntfy = build_notifier(&cfg, http.clone());

        cfg.notify_ntfy_url = None;
        cfg.notify_webhook_url = Some("https://example.invalid/hook".to_string());
        let _webhook = build_notifier(&cfg, http);
    }
}
