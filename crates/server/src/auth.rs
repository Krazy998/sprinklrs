use std::convert::Infallible;
use std::sync::Arc;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::request::Parts;
use axum::http::StatusCode;
use sha2::{Digest, Sha256};

use crate::state::AppState;

pub const SESSION_COOKIE_NAME: &str = "sprinklrs_session";

/// Authenticated principal extracted from either a session cookie or Bearer API token.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub principal: String,
}

pub fn hash_password(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

pub fn verify_password(password: &str, encoded_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(encoded_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn generate_secret_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable");
    hex::encode(bytes)
}

pub fn hash_token(raw_token: &str) -> String {
    hex::encode(Sha256::digest(raw_token.as_bytes()))
}

pub fn extract_session_cookie(parts: &Parts) -> Option<String> {
    let cookie_hdr = parts.headers.get(COOKIE)?.to_str().ok()?;
    for pair in cookie_hdr.split(';') {
        let mut kv = pair.trim().splitn(2, '=');
        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
            if k == SESSION_COOKIE_NAME && !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        // 1. Check `Authorization: Bearer <token>`
        if let Some(auth_hdr) = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if let Some(raw) = auth_hdr.strip_prefix("Bearer ").map(str::trim) {
                let hashed = hash_token(raw);
                if let Ok(store) = state.store.lock() {
                    if let Ok(Some(name)) = store.validate_api_token(&hashed) {
                        return Ok(AuthUser {
                            principal: format!("token:{name}"),
                        });
                    }
                }
            }
        }

        // 2. Check session cookie
        if let Some(raw_cookie) = extract_session_cookie(parts) {
            let hashed = hash_token(&raw_cookie);
            if let Ok(store) = state.store.lock() {
                if let Ok(Some(username)) = store.validate_session(&hashed) {
                    return Ok(AuthUser {
                        principal: username,
                    });
                }
            }
        }

        Err(StatusCode::UNAUTHORIZED)
    }
}

impl OptionalFromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Option<Self>, Self::Rejection> {
        Ok(
            <Self as FromRequestParts<Arc<AppState>>>::from_request_parts(parts, state)
                .await
                .ok(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_password_hash_and_verify() {
        let hash = hash_password("super-secret-sprinkler").expect("hash succeeds");
        assert!(verify_password("super-secret-sprinkler", &hash));
        assert!(!verify_password("wrong-password", &hash));
    }
}
