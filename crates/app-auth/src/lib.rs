//! Zero-container hexagonal single-owner authentication (signed session cookies, Bearer tokens,
//! and `X-API-Key` header) enforced across all `/api/*` endpoints.
//!
//! Designed behind the [`AuthProvider`] port so multi-user OIDC can be swapped in cleanly later.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_http::ApiError;
use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::sync::Arc;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

/// Cookie name used for browser session tokens.
pub const SESSION_COOKIE_NAME: &str = "app_session";

/// Authenticated identity attached to request extensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthPrincipal {
    /// Authenticated subject (owner username).
    pub subject: String,
    /// Authentication mechanism (`session` or `api_key`).
    pub method: String,
    /// Expiration timestamp (UTC) for session tokens.
    pub expires_at: Option<DateTime<Utc>>,
}

/// Hexagonal port for credential verification and token management.
pub trait AuthProvider: Send + Sync {
    /// Verify username/password and issue a signed session token.
    fn login(&self, username: &str, password: &str) -> AppResult<(String, AuthPrincipal)>;
    /// Verify a signed session token (from cookie or `Authorization: Bearer`).
    fn verify_session(&self, token: &str) -> AppResult<AuthPrincipal>;
    /// Verify a static personal API key (`X-API-Key`).
    fn verify_api_key(&self, key: &str) -> AppResult<AuthPrincipal>;
}

/// Zero-container single-owner [`AuthProvider`] backed by constant-time comparisons & HMAC-SHA256.
#[derive(Clone)]
pub struct SingleOwnerAuth {
    username: String,
    password: SecretString,
    api_key: SecretString,
    signing_key: SecretString,
    ttl_secs: u64,
}

impl SingleOwnerAuth {
    /// Build from [`AppConfig`].
    #[must_use]
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            username: config.owner_username.clone(),
            password: config.owner_password.clone(),
            api_key: config.owner_api_key.clone(),
            signing_key: config.auth_signing_key.clone(),
            ttl_secs: config.auth_session_ttl_secs,
        }
    }

    fn sign(&self, payload: &str) -> AppResult<String> {
        let mut mac = HmacSha256::new_from_slice(self.signing_key.expose().as_bytes())
            .map_err(|e| AppError::Internal(format!("hmac init failed: {e}")))?;
        mac.update(payload.as_bytes());
        Ok(URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
    }
}

impl AuthProvider for SingleOwnerAuth {
    fn login(&self, username: &str, password: &str) -> AppResult<(String, AuthPrincipal)> {
        let user_ok: bool = username.as_bytes().ct_eq(self.username.as_bytes()).into();
        let pass_ok: bool = password
            .as_bytes()
            .ct_eq(self.password.expose().as_bytes())
            .into();
        if !(user_ok && pass_ok) {
            return Err(AppError::Unauthorized("invalid credentials".to_string()));
        }

        let ttl = i64::try_from(self.ttl_secs).unwrap_or(86_400);
        let expires_at = Utc::now() + Duration::seconds(ttl);
        let payload = format!("{}:{}", self.username, expires_at.timestamp());
        let encoded_payload = URL_SAFE_NO_PAD.encode(payload.as_bytes());
        let sig = self.sign(&encoded_payload)?;
        let token = format!("{encoded_payload}.{sig}");
        let principal = AuthPrincipal {
            subject: self.username.clone(),
            method: "session".to_string(),
            expires_at: Some(expires_at),
        };
        Ok((token, principal))
    }

    fn verify_session(&self, token: &str) -> AppResult<AuthPrincipal> {
        let Some((encoded_payload, provided_sig)) = token.split_once('.') else {
            return Err(AppError::Unauthorized(
                "malformed session token".to_string(),
            ));
        };
        let expected_sig = self.sign(encoded_payload)?;
        let sig_ok: bool = provided_sig
            .as_bytes()
            .ct_eq(expected_sig.as_bytes())
            .into();
        if !sig_ok {
            return Err(AppError::Unauthorized(
                "invalid session signature".to_string(),
            ));
        }

        let decoded = URL_SAFE_NO_PAD
            .decode(encoded_payload)
            .map_err(|_| AppError::Unauthorized("invalid token encoding".to_string()))?;
        let text = String::from_utf8(decoded)
            .map_err(|_| AppError::Unauthorized("invalid token utf8".to_string()))?;
        let Some((subject, exp_str)) = text.rsplit_once(':') else {
            return Err(AppError::Unauthorized("malformed token claims".to_string()));
        };
        let exp_ts: i64 = exp_str
            .parse()
            .map_err(|_| AppError::Unauthorized("invalid token expiry".to_string()))?;
        let expires_at = DateTime::<Utc>::from_timestamp(exp_ts, 0)
            .ok_or_else(|| AppError::Unauthorized("invalid expiry timestamp".to_string()))?;
        if expires_at <= Utc::now() {
            return Err(AppError::Unauthorized("session expired".to_string()));
        }

        Ok(AuthPrincipal {
            subject: subject.to_string(),
            method: "session".to_string(),
            expires_at: Some(expires_at),
        })
    }

    fn verify_api_key(&self, key: &str) -> AppResult<AuthPrincipal> {
        let ok: bool = key
            .as_bytes()
            .ct_eq(self.api_key.expose().as_bytes())
            .into();
        if !ok {
            return Err(AppError::Unauthorized("invalid api key".to_string()));
        }
        Ok(AuthPrincipal {
            subject: self.username.clone(),
            method: "api_key".to_string(),
            expires_at: None,
        })
    }
}

/// Axum middleware enforcing authentication on all `/api/*` routes (exempting `/api/v1/auth/login`).
pub async fn require_auth(
    State(auth): State<Arc<dyn AuthProvider>>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let path = req.uri().path();
    if !path.starts_with("/api/") || path == "/api/v1/auth/login" {
        return Ok(next.run(req).await);
    }

    let principal =
        if let Some(api_key) = req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) {
            auth.verify_api_key(api_key)?
        } else if let Some(bearer) = req
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
        {
            auth.verify_session(bearer)?
        } else if let Some(cookie_token) = extract_cookie(req.headers(), SESSION_COOKIE_NAME) {
            auth.verify_session(&cookie_token)?
        } else {
            return Err(ApiError::new(AppError::Unauthorized(
                "missing credentials (cookie, Bearer token, or X-API-Key)".to_string(),
            )));
        };

    req.extensions_mut().insert(principal);
    Ok(next.run(req).await)
}

fn extract_cookie(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    for pair in raw.split(';') {
        let trimmed = pair.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_and_verify_session_round_trip() {
        let cfg = AppConfig::from_env().expect("default config");
        let auth = SingleOwnerAuth::from_config(&cfg);
        let (token, principal) = auth
            .login("owner", "change-me-owner-pass")
            .expect("valid login");
        assert_eq!(principal.subject, "owner");
        let verified = auth.verify_session(&token).expect("valid token");
        assert_eq!(verified.subject, "owner");
        assert!(auth.login("owner", "wrong").is_err());
        assert!(auth.verify_session("tampered.sig").is_err());
    }

    #[test]
    fn verify_api_key_accepts_valid_and_rejects_invalid() {
        let cfg = AppConfig::from_env().expect("default config");
        let auth = SingleOwnerAuth::from_config(&cfg);
        assert!(auth.verify_api_key("dev-owner-api-key-change-me").is_ok());
        assert!(auth.verify_api_key("wrong").is_err());
    }
}
