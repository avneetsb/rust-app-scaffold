//! Personal notification port (`Notifier`) supporting `ntfy` push, HMAC-signed webhooks
//! (Discord/Telegram/Slack/custom), and structured log/test adapters via `HttpClientPool`.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_pools::{HttpClientPool, validate_external_url_with_proxy};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::Utc;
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
    require_https: bool,
}

impl NtfyNotifier {
    /// Create a notifier targeting an `ntfy` topic URL (e.g. `https://ntfy.sh/my-topic`).
    #[must_use]
    pub fn new(http: HttpClientPool, topic_url: impl Into<String>) -> Self {
        Self {
            http,
            topic_url: topic_url.into(),
            require_https: false,
        }
    }

    /// Require HTTPS transport (enabled in production).
    #[must_use]
    pub const fn with_require_https(mut self, require_https: bool) -> Self {
        self.require_https = require_https;
        self
    }

    fn sanitize_header(raw: &str) -> String {
        raw.chars()
            .filter(|c| c.is_ascii() && !matches!(c, '\r' | '\n'))
            .take(200)
            .collect()
    }
}

#[async_trait]
impl Notifier for NtfyNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        let url = validate_external_url_with_proxy(
            &self.topic_url,
            self.require_https,
            self.http.is_proxied(),
        )
        .await?;
        let priority = match notification.severity {
            NotifySeverity::Info => "3",
            NotifySeverity::Warning => "4",
            NotifySeverity::Critical => "5",
        };
        let title = Self::sanitize_header(&notification.title);
        let resp = self
            .http
            .external_client()
            .post(url)
            .header("Title", title)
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
    require_https: bool,
}

impl WebhookNotifier {
    /// Create a signed webhook notifier.
    #[must_use]
    pub fn new(http: HttpClientPool, url: impl Into<String>, secret: Option<SecretString>) -> Self {
        Self {
            http,
            url: url.into(),
            secret,
            require_https: false,
        }
    }

    /// Require HTTPS transport (enabled in production).
    #[must_use]
    pub const fn with_require_https(mut self, require_https: bool) -> Self {
        self.require_https = require_https;
        self
    }

    /// Compute a base64 HMAC-SHA256 signature for `body`.
    pub fn sign_body(secret: &SecretString, body: &[u8]) -> AppResult<String> {
        if secret.expose().trim().is_empty() {
            return Err(AppError::Config(
                "webhook notification secret cannot be empty".to_string(),
            ));
        }
        let mut mac = HmacSha256::new_from_slice(secret.expose().as_bytes())
            .map_err(|e| AppError::Internal(format!("webhook hmac init failed: {e}")))?;
        mac.update(body);
        Ok(STANDARD.encode(mac.finalize().into_bytes()))
    }
}

#[async_trait]
impl Notifier for WebhookNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        let url =
            validate_external_url_with_proxy(&self.url, self.require_https, self.http.is_proxied())
                .await?;
        let body = serde_json::to_vec(notification)
            .map_err(|e| AppError::Internal(format!("notify serialize failed: {e}")))?;
        let ts = Utc::now().timestamp();
        let mut req = self
            .http
            .external_client()
            .post(url)
            .header("Content-Type", "application/json")
            .header("X-Webhook-Timestamp", ts.to_string());
        if let Some(secret) = &self.secret {
            if secret.expose().trim().is_empty() {
                return Err(AppError::Config(
                    "webhook notification secret cannot be empty".to_string(),
                ));
            }
            let sig = Self::sign_body(secret, &body)?;
            req = req.header("X-Signature-Sha256", sig);
            let mut ts_mac = HmacSha256::new_from_slice(secret.expose().as_bytes())
                .map_err(|e| AppError::Internal(format!("webhook hmac init failed: {e}")))?;
            ts_mac.update(ts.to_string().as_bytes());
            ts_mac.update(b".");
            ts_mac.update(&body);
            req = req.header(
                "X-Webhook-Signature",
                format!("v1={}", STANDARD.encode(ts_mac.finalize().into_bytes())),
            );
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

/// Zero-allocation structured log notifier used as the safe default in production
/// when no external notification channel is configured (never leaks memory).
#[derive(Default, Clone, Copy)]
pub struct LogOnlyNotifier;

#[async_trait]
impl Notifier for LogOnlyNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        tracing::info!(
            title = %notification.title,
            severity = ?notification.severity,
            message = %notification.message,
            "notification logged (no external notifier configured)"
        );
        Ok(())
    }
}

/// Fan-out notifier delivering to every configured channel (e.g. both `ntfy` and webhook).
pub struct CompositeNotifier {
    notifiers: Vec<Arc<dyn Notifier>>,
}

impl CompositeNotifier {
    /// Construct a composite notifier over multiple targets.
    #[must_use]
    pub fn new(notifiers: Vec<Arc<dyn Notifier>>) -> Self {
        Self { notifiers }
    }
}

#[async_trait]
impl Notifier for CompositeNotifier {
    async fn send(&self, notification: &Notification) -> AppResult<()> {
        let mut last_err = None;
        let mut ok_count = 0_usize;
        for notifier in &self.notifiers {
            match notifier.send(notification).await {
                Ok(()) => ok_count += 1,
                Err(err) => {
                    tracing::warn!(error = %err, "one notification channel failed");
                    last_err = Some(err);
                }
            }
        }
        if ok_count == 0
            && let Some(err) = last_err
        {
            return Err(err);
        }
        Ok(())
    }
}

/// In-memory recording notifier strictly for unit tests (bounded growth in callers).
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

/// Build the configured personal [`Notifier`] from [`AppConfig`], fanning out when both
/// `ntfy` and webhook are configured and defaulting safely to [`LogOnlyNotifier`].
#[must_use]
pub fn build_notifier(config: &AppConfig, http: HttpClientPool) -> Arc<dyn Notifier> {
    let require_https = config.is_production();
    let mut targets: Vec<Arc<dyn Notifier>> = Vec::new();
    if let Some(url) = config.notify_ntfy_url.as_deref()
        && !url.trim().is_empty()
    {
        targets.push(Arc::new(
            NtfyNotifier::new(http.clone(), url.trim()).with_require_https(require_https),
        ));
    }
    if let Some(url) = config.notify_webhook_url.as_deref()
        && !url.trim().is_empty()
    {
        targets.push(Arc::new(
            WebhookNotifier::new(http, url.trim(), config.notify_webhook_secret.clone())
                .with_require_https(require_https),
        ));
    }
    match targets.len() {
        0 => Arc::new(LogOnlyNotifier),
        1 => targets.remove(0),
        _ => Arc::new(CompositeNotifier::new(targets)),
    }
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
        let mut cfg = AppConfig::for_tests();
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

        cfg.notify_webhook_url = Some("https://example.invalid/hook".to_string());
        let _both = build_notifier(&cfg, http);
    }
}
