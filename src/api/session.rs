use crate::config::TransportMode;
use crate::errors::{Result, WoltError};
use crate::storage::secure_storage::{SecretStorageKind, SecureStorage};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use uuid::Uuid;

/// Wolt session secrets stored exclusively in `SecureStorage` (OS keyring or 0600 secret file).
/// Uses a separate `rotated_refresh_token` slot so the user's bootstrap refresh token stays
/// pinned while surviving single-use refresh rotations across short-lived CLI invocations.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct WoltSession {
    pub mode: TransportMode,
    pub access_token: Option<String>,
    pub bootstrap_refresh_token: Option<String>,
    pub rotated_refresh_token: Option<String>,
    pub web_client_id: Option<String>,
    pub account_name: Option<String>,
    pub mock_active: bool,
}

impl fmt::Debug for WoltSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WoltSession")
            .field("mode", &self.mode)
            .field("has_access_token", &self.access_token.is_some())
            .field(
                "has_bootstrap_refresh_token",
                &self.bootstrap_refresh_token.is_some(),
            )
            .field(
                "has_rotated_refresh_token",
                &self.rotated_refresh_token.is_some(),
            )
            .field("account_name", &self.account_name)
            .field("mock_active", &self.mock_active)
            .finish()
    }
}

impl WoltSession {
    pub fn ensure_client_id(&mut self) -> String {
        if let Some(ref id) = self.web_client_id {
            if !id.is_empty() {
                return id.clone();
            }
        }
        let id = Uuid::new_v4().to_string();
        self.web_client_id = Some(id.clone());
        id
    }

    pub fn has_any_refresh(&self) -> bool {
        self.rotated_refresh_token.is_some() || self.bootstrap_refresh_token.is_some()
    }

    pub fn refresh_candidates(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(ref r) = self.rotated_refresh_token {
            if !r.is_empty() {
                out.push(r.clone());
            }
        }
        if let Some(ref b) = self.bootstrap_refresh_token {
            if !b.is_empty() && !out.contains(b) {
                out.push(b.clone());
            }
        }
        out
    }
}

/// Unwrap Wolt cookie/header token strings that arrive URL-encoded, quoted, or `Bearer ` prefixed.
pub fn unwrap_token(raw: &str) -> String {
    let mut t = raw.trim().to_string();
    for _ in 0..6 {
        let prev = t.clone();
        if let Some(rest) = t
            .strip_prefix("Bearer ")
            .or_else(|| t.strip_prefix("bearer "))
        {
            t = rest.trim().to_string();
        }
        if t.starts_with('"') && t.ends_with('"') && t.len() > 1 {
            t = t[1..t.len() - 1].to_string();
        }
        if t.contains('%') {
            if let Some(decoded) = url::form_urlencoded::parse(format!("x={t}").as_bytes())
                .find(|(k, _)| k == "x")
                .map(|(_, v)| v.into_owned())
            {
                t = decoded;
            }
        }
        if t == prev {
            break;
        }
    }
    t
}

/// Extract `exp` claim (Unix epoch seconds) from a JWT without verifying signature.
pub fn jwt_expiry_epoch(token: &str) -> Option<i64> {
    let clean = token.strip_prefix("Bearer ").unwrap_or(token).trim();
    let payload_b64 = clean.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.get("exp").and_then(|e| e.as_i64())
}

pub fn jwt_minutes_left(token: &str) -> Option<i64> {
    let exp = jwt_expiry_epoch(token)?;
    let now = chrono::Utc::now().timestamp();
    Some((exp - now) / 60)
}

pub fn extract_wrtoken_from_cookie_header(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let name = k.trim().to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "__wrtoken" | "wrtoken" | "refresh_token" | "refreshtoken"
            ) {
                let val = unwrap_token(v);
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }
    None
}

pub struct SessionManager {
    storage: SecureStorage,
}

impl SessionManager {
    pub fn new(storage: SecureStorage) -> Self {
        Self { storage }
    }

    pub fn storage_kind(&self) -> SecretStorageKind {
        self.storage.kind()
    }

    pub fn load(&self) -> Result<Option<WoltSession>> {
        match self.storage.load_session_json()? {
            Some(raw) => {
                let s = serde_json::from_str::<WoltSession>(&raw).map_err(|e| {
                    WoltError::SecureStorage(format!("Stored session corrupted: {e}"))
                })?;
                Ok(Some(s))
            }
            None => Ok(None),
        }
    }

    pub fn save(&self, session: &WoltSession) -> Result<()> {
        let json = serde_json::to_string(session)
            .map_err(|e| WoltError::SecureStorage(format!("Failed serializing session: {e}")))?;
        self.storage.save_session_json(&json)
    }

    pub fn clear(&self) -> Result<()> {
        self.storage.clear_session()
    }
}
