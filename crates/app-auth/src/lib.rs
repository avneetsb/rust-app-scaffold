//! Zero-container hexagonal single-owner authentication (Argon2id password hashes or dev
//! plaintext, SHA-256 constant-time comparisons, versioned HMAC session cookies, Bearer tokens,
//! CSRF `Origin` checks, and `X-API-Key` header) enforced across all `/api/*` endpoints.
//!
//! Designed behind the [`AuthProvider`] port so multi-user OIDC can be swapped in cleanly later.

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_http::ApiError;
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method},
    middleware::Next,
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

/// Cookie name used for browser session tokens.
pub const SESSION_COOKIE_NAME: &str = "app_session";

/// Hash a plaintext password with Argon2id and a CSPRNG salt (PHC string format).
pub fn hash_password(password: &str) -> AppResult<String> {
    if password.is_empty() {
        return Err(AppError::Validation("password cannot be empty".to_string()));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("argon2 hash failed: {e}")))
}

fn ct_eq_sha256(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    ha.ct_eq(&hb).into()
}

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

/// Zero-container single-owner [`AuthProvider`] backed by Argon2id, SHA-256 constant-time
/// checks, and versioned HMAC-SHA256 session tokens.
#[derive(Clone)]
pub struct SingleOwnerAuth {
    username: String,
    password: SecretString,
    password_hash: Option<SecretString>,
    api_key: SecretString,
    signing_key: SecretString,
    session_version: u32,
    ttl_secs: u64,
}

impl SingleOwnerAuth {
    /// Build from [`AppConfig`].
    #[must_use]
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            username: config.owner_username.clone(),
            password: config.owner_password.clone(),
            password_hash: config.owner_password_hash.clone(),
            api_key: config.owner_api_key.clone(),
            signing_key: config.auth_signing_key.clone(),
            session_version: config.auth_session_version,
            ttl_secs: config.auth_session_ttl_secs,
        }
    }

    fn verify_password(&self, candidate: &str) -> bool {
        if let Some(phc) = self.password_hash.as_ref()
            && !phc.expose().trim().is_empty()
        {
            let Ok(parsed) = PasswordHash::new(phc.expose()) else {
                return false;
            };
            return Argon2::default()
                .verify_password(candidate.as_bytes(), &parsed)
                .is_ok();
        }
        ct_eq_sha256(candidate, self.password.expose())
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
        let user_ok = ct_eq_sha256(username, &self.username);
        let pass_ok = self.verify_password(password);
        if !(user_ok && pass_ok) {
            return Err(AppError::Unauthorized("invalid credentials".to_string()));
        }

        let ttl = i64::try_from(self.ttl_secs).unwrap_or(86_400);
        let expires_at = Utc::now() + Duration::seconds(ttl);
        let payload = format!(
            "{}:{}:{}",
            self.username,
            self.session_version,
            expires_at.timestamp()
        );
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
        if !ct_eq_sha256(provided_sig, &expected_sig) {
            return Err(AppError::Unauthorized(
                "invalid session signature".to_string(),
            ));
        }

        let decoded = URL_SAFE_NO_PAD
            .decode(encoded_payload)
            .map_err(|_| AppError::Unauthorized("invalid token encoding".to_string()))?;
        let text = String::from_utf8(decoded)
            .map_err(|_| AppError::Unauthorized("invalid token utf8".to_string()))?;
        let parts: Vec<&str> = text.rsplitn(3, ':').collect();
        if parts.len() != 3 {
            return Err(AppError::Unauthorized("malformed token claims".to_string()));
        }
        let exp_ts: i64 = parts[0]
            .parse()
            .map_err(|_| AppError::Unauthorized("invalid token expiry".to_string()))?;
        let version: u32 = parts[1]
            .parse()
            .map_err(|_| AppError::Unauthorized("invalid token version".to_string()))?;
        let subject = parts[2];

        if version != self.session_version {
            return Err(AppError::Unauthorized("session revoked".to_string()));
        }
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
        if !ct_eq_sha256(key, self.api_key.expose()) {
            return Err(AppError::Unauthorized("invalid api key".to_string()));
        }
        Ok(AuthPrincipal {
            subject: self.username.clone(),
            method: "api_key".to_string(),
            expires_at: None,
        })
    }
}

fn validate_csrf_origin(method: &Method, headers: &HeaderMap) -> AppResult<()> {
    let is_mutation = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if !is_mutation {
        return Ok(());
    }
    let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) else {
        return Ok(());
    };
    let origin_host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .unwrap_or(origin)
        .split('/')
        .next()
        .unwrap_or("");
    let expected_host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get("host"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !expected_host.is_empty() && !origin_host.eq_ignore_ascii_case(expected_host) {
        return Err(AppError::Forbidden(
            "cross-origin state-changing request rejected".to_string(),
        ));
    }
    Ok(())
}

/// Axum middleware enforcing authentication and CSRF origin protection on all `/api/*` routes
/// (exempting `/api/v1/auth/login`).
pub async fn require_auth(
    State(auth): State<Arc<dyn AuthProvider>>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let path = req.uri().path();
    if !path.starts_with("/api/") || path == "/api/v1/auth/login" {
        return Ok(next.run(req).await);
    }

    let principal = if let Some(api_key) = extract_api_key_header(req.headers()) {
        auth.verify_api_key(api_key)?
    } else if let Some(bearer) = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
    {
        auth.verify_session(bearer)?
    } else if let Some(cookie_token) = extract_cookie(req.headers(), SESSION_COOKIE_NAME) {
        validate_csrf_origin(req.method(), req.headers())?;
        auth.verify_session(&cookie_token)?
    } else {
        return Err(ApiError::new(AppError::Unauthorized(
            "missing credentials (cookie, Bearer token, or X-API-Key)".to_string(),
        )));
    };

    req.extensions_mut().insert(principal);
    Ok(next.run(req).await)
}

fn extract_api_key_header(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|h| h.strip_prefix("ApiKey "))
        })
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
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
    use axum::http::HeaderValue;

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
    fn argon2id_hash_login_and_session_revocation() {
        let mut cfg = AppConfig::from_env().expect("default config");
        let hash = hash_password("strong-pass-123").expect("hash ok");
        assert!(hash.starts_with("$argon2id$"));
        cfg.owner_password_hash = Some(SecretString::new(hash));
        let auth = SingleOwnerAuth::from_config(&cfg);
        let (token, _) = auth.login("owner", "strong-pass-123").expect("argon2 ok");
        assert!(auth.login("owner", "change-me-owner-pass").is_err());
        assert!(auth.verify_session(&token).is_ok());

        cfg.auth_session_version += 1;
        let revoked_auth = SingleOwnerAuth::from_config(&cfg);
        assert!(revoked_auth.verify_session(&token).is_err());
    }

    #[test]
    fn csrf_rejects_mismatched_origin_on_mutations() {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("app.example.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.net"),
        );
        assert!(validate_csrf_origin(&Method::POST, &headers).is_err());
        assert!(validate_csrf_origin(&Method::GET, &headers).is_ok());

        headers.insert(
            "origin",
            HeaderValue::from_static("https://app.example.com"),
        );
        assert!(validate_csrf_origin(&Method::POST, &headers).is_ok());
    }

    #[test]
    fn verify_api_key_accepts_valid_and_rejects_invalid() {
        let cfg = AppConfig::from_env().expect("default config");
        let auth = SingleOwnerAuth::from_config(&cfg);
        assert!(auth.verify_api_key("dev-owner-api-key-change-me").is_ok());
        assert!(auth.verify_api_key("wrong").is_err());
    }

    #[test]
    fn extracts_api_key_from_x_api_key_and_authorization_header() {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("k-header"));
        assert_eq!(extract_api_key_header(&headers), Some("k-header"));

        let mut authz_headers = HeaderMap::new();
        authz_headers.insert(
            "authorization",
            HeaderValue::from_static("ApiKey k-alertmanager"),
        );
        assert_eq!(
            extract_api_key_header(&authz_headers),
            Some("k-alertmanager")
        );

        let mut bearer_headers = HeaderMap::new();
        bearer_headers.insert("authorization", HeaderValue::from_static("Bearer tok"));
        assert_eq!(extract_api_key_header(&bearer_headers), None);
    }
}
