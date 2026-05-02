use std::fmt::Write as _;

use argon2::{
    password_hash::{
        rand_core::OsRng as PasswordOsRng, PasswordHash, PasswordHasher, PasswordVerifier,
        SaltString,
    },
    Argon2,
};
use axum::http::{header, HeaderMap};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use tracing::info;

use crate::{
    db,
    error::AppError,
    models::{AuthResponse, AuthUser},
    routes::AppState,
};

pub const WEB_SESSION_COOKIE: &str = "rw_session";

pub fn normalize_email(email: &str) -> Result<String, AppError> {
    let normalized = email.trim().to_lowercase();
    if normalized.len() < 3 || !normalized.contains('@') {
        return Err(AppError::bad_request("valid email is required"));
    }
    Ok(normalized)
}

pub fn display_name_from_email(email: &str) -> String {
    email
        .split('@')
        .next()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Job Seeker")
        .replace(['.', '_', '-'], " ")
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    if password.len() < 8 {
        return Err(AppError::bad_request(
            "password must be at least 8 characters",
        ));
    }
    let salt = SaltString::generate(&mut PasswordOsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| AppError::internal(format!("failed to hash password: {err}")))
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed_hash) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn generate_otp_code() -> String {
    let value = OsRng.next_u32() % 1_000_000;
    format!("{value:06}")
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn bearer_token(headers: &HeaderMap) -> Result<String, AppError> {
    let Some(value) = headers.get(header::AUTHORIZATION) else {
        return Err(AppError::unauthorized("missing bearer token"));
    };
    let value = value
        .to_str()
        .map_err(|_| AppError::unauthorized("invalid authorization header"))?;
    let Some(token) = value.strip_prefix("Bearer ") else {
        return Err(AppError::unauthorized(
            "authorization must use bearer token",
        ));
    };
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(AppError::unauthorized("empty bearer token"));
    }
    Ok(trimmed.to_string())
}

pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies.split(';').find_map(|cookie| {
        let (name, value) = cookie.trim().split_once('=')?;
        if name == WEB_SESSION_COOKIE {
            let token = value.trim();
            if token.is_empty() {
                None
            } else {
                Some(token.to_string())
            }
        } else {
            None
        }
    })
}

pub fn web_session_token(headers: &HeaderMap) -> Result<String, AppError> {
    if headers.contains_key(header::AUTHORIZATION) {
        return bearer_token(headers);
    }
    cookie_token(headers)
        .ok_or_else(|| AppError::unauthorized("missing session cookie or bearer token"))
}

pub async fn current_user(state: &AppState, headers: &HeaderMap) -> Result<AuthUser, AppError> {
    let token = bearer_token(headers)?;
    let token_hash = hash_token(&token);
    db::user_for_active_session(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| AppError::unauthorized("session expired or revoked"))
}

pub async fn current_web_user(state: &AppState, headers: &HeaderMap) -> Result<AuthUser, AppError> {
    let token = web_session_token(headers)?;
    let token_hash = hash_token(&token);
    db::user_for_active_session(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| AppError::unauthorized("session expired or revoked"))
}

pub async fn issue_session(
    state: &AppState,
    user: AuthUser,
    headers: &HeaderMap,
) -> Result<AuthResponse, AppError> {
    let token = generate_session_token();
    let token_hash = hash_token(&token);
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    let expires_at = db::create_session(
        &state.pool,
        user.id,
        &token_hash,
        user_agent,
        state.config.auth_session_ttl_hours,
    )
    .await?;
    Ok(AuthResponse {
        token,
        user,
        expires_at,
    })
}

pub fn session_cookie(token: &str, expires_at: DateTime<Utc>) -> String {
    let max_age_seconds = (expires_at - Utc::now()).num_seconds().max(0);
    format!(
        "{WEB_SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_seconds}"
    )
}

pub fn expired_session_cookie() -> String {
    format!("{WEB_SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

pub async fn create_and_log_otp(state: &AppState, email: &str) -> Result<(), AppError> {
    let code = generate_otp_code();
    let code_hash = hash_token(&code);
    db::create_otp_code(&state.pool, email, &code_hash, state.config.otp_ttl_minutes).await?;

    // In dev mode the code is intentionally logged instead of requiring SMTP; production can
    // replace this boundary with an email sender without changing auth semantics.
    if state.config.dev_log_auth_codes {
        info!(email = %email, code = %code, "passwordless auth code generated");
    }
    Ok(())
}
