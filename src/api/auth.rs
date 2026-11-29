use crate::api::models::AuthStatus;
use crate::api::session::{
    extract_wrtoken_from_cookie_header, jwt_expiry_epoch, jwt_minutes_left, unwrap_token,
    SessionManager, WoltSession,
};
use crate::api::transport::{HttpTransport, WOLT_CLIENT_VERSION, WOLT_SESSION_SENTINEL};
use crate::config::{AppConfig, TransportMode};
use crate::errors::{Result, WoltError};
use serde::Deserialize;
use serde_json::Value;
use std::io::{self, BufRead, Write};
use std::process::Command;

#[derive(Debug, Deserialize)]
struct WauthTokenReply {
    access_token: Option<String>,
    #[serde(rename = "accessToken")]
    access_token_camel: Option<String>,
    refresh_token: Option<String>,
    #[serde(rename = "refreshToken")]
    refresh_token_camel: Option<String>,
}

pub struct AuthService<'a> {
    cfg: &'a AppConfig,
    transport: &'a HttpTransport,
    sessions: &'a SessionManager,
}

impl<'a> AuthService<'a> {
    pub fn new(
        cfg: &'a AppConfig,
        transport: &'a HttpTransport,
        sessions: &'a SessionManager,
    ) -> Self {
        Self {
            cfg,
            transport,
            sessions,
        }
    }

    pub fn status(&self) -> Result<AuthStatus> {
        let storage_kind = self.sessions.storage_kind().to_string();
        if self.cfg.general.transport == TransportMode::Mock {
            let loaded = self.sessions.load()?;
            let active = loaded.as_ref().map(|s| s.mock_active).unwrap_or(false);
            return Ok(AuthStatus {
                authenticated: active,
                mode: TransportMode::Mock,
                storage_kind,
                account_name: loaded.and_then(|s| s.account_name),
                access_token_minutes_left: None,
                has_refresh_token: false,
                detail: if active {
                    "Mock session active (explicit `--mock` mode).".into()
                } else {
                    "Mock mode, not logged in. Run `woltctl --mock auth login`.".into()
                },
            });
        }

        let Some(sess) = self.sessions.load()? else {
            return Ok(AuthStatus {
                authenticated: false,
                mode: TransportMode::Live,
                storage_kind,
                account_name: None,
                access_token_minutes_left: None,
                has_refresh_token: false,
                detail: "Not authenticated. Run `woltctl auth login`.".into(),
            });
        };

        let mins = sess.access_token.as_deref().and_then(jwt_minutes_left);
        let has_refresh = sess.has_any_refresh();
        let valid_now = mins.map(|m| m > 0).unwrap_or(sess.access_token.is_some());

        Ok(AuthStatus {
            authenticated: valid_now || has_refresh,
            mode: TransportMode::Live,
            storage_kind,
            account_name: sess.account_name.clone(),
            access_token_minutes_left: mins,
            has_refresh_token: has_refresh,
            detail: if valid_now {
                "Authenticated with Wolt consumer session.".into()
            } else if has_refresh {
                "Access JWT expired; refresh token stored and will auto-refresh on next authenticated request.".into()
            } else {
                "Stored session has no valid token or refresh token. Run `woltctl auth login`."
                    .into()
            },
        })
    }

    pub fn logout(&self) -> Result<()> {
        self.sessions.clear()
    }

    pub async fn login(&self, token_input: Option<String>, no_browser: bool) -> Result<AuthStatus> {
        if self.cfg.general.transport == TransportMode::Mock {
            let sess = WoltSession {
                mode: TransportMode::Mock,
                mock_active: true,
                account_name: Some("Mock Consumer".into()),
                ..Default::default()
            };
            self.sessions.save(&sess)?;
            return self.status();
        }

        let raw = match token_input {
            Some(t) => t,
            None => self.prompt_browser_login(no_browser)?,
        };

        self.store_and_verify_input(&raw).await
    }

    fn prompt_browser_login(&self, no_browser: bool) -> Result<String> {
        let login_url = format!("{}/login", self.cfg.network.web_base.trim_end_matches('/'));
        eprintln!("Wolt Consumer Authentication");
        eprintln!("----------------------------");
        if !no_browser {
            eprintln!("Opening Wolt login page in your default browser:");
            eprintln!("  {login_url}");
            if let Err(e) = open_system_browser(&login_url) {
                eprintln!("Could not open browser automatically ({e}). Open {login_url} manually.");
            }
        } else {
            eprintln!("Open this URL in your browser and sign in:");
            eprintln!("  {login_url}");
        }
        eprintln!();
        eprintln!("After logging in on wolt.com, provide ONE of:");
        eprintln!("  - The `__wrtoken` cookie value (recommended — enables automatic JWT renewal)");
        eprintln!("  - A full `Cookie:` header containing `__wrtoken=...`");
        eprintln!("  - A JSON object `{{\"refresh_token\":\"...\"}}` from `authentication.wolt.com/v1/wauth2/access_token`");
        eprintln!("  - Or an `access_token` JWT (`eyJ...`)");
        eprintln!();
        eprint!("Paste token or Cookie header (input stored securely in keyring): ");
        io::stderr().flush().ok();

        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| WoltError::Validation(format!("Failed reading token input: {e}")))?;
        let trimmed = line.trim().to_string();
        if trimmed.is_empty() {
            return Err(WoltError::UserCancelled);
        }
        Ok(trimmed)
    }

    pub async fn store_and_verify_input(&self, raw: &str) -> Result<AuthStatus> {
        let trimmed = raw
            .trim()
            .strip_prefix("Cookie:")
            .or_else(|| raw.trim().strip_prefix("cookie:"))
            .unwrap_or(raw.trim())
            .trim();

        let mut sess = self.sessions.load()?.unwrap_or_default();
        sess.mode = TransportMode::Live;
        sess.ensure_client_id();

        if trimmed.starts_with('{') {
            let v: Value = serde_json::from_str(trimmed)
                .map_err(|e| WoltError::Validation(format!("Invalid JSON token payload: {e}")))?;
            if let Some(at) = v
                .get("access_token")
                .or_else(|| v.get("accessToken"))
                .and_then(|x| x.as_str())
            {
                sess.access_token = Some(unwrap_token(at));
            }
            if let Some(rt) = v
                .get("refresh_token")
                .or_else(|| v.get("refreshToken"))
                .and_then(|x| x.as_str())
            {
                sess.bootstrap_refresh_token = Some(unwrap_token(rt));
                sess.rotated_refresh_token = None;
            }
        } else if let Some(rt) = extract_wrtoken_from_cookie_header(trimmed) {
            sess.bootstrap_refresh_token = Some(rt);
            sess.rotated_refresh_token = None;
        } else {
            let unwrapped = unwrap_token(trimmed);
            if unwrapped.split('.').count() == 3 && unwrapped.starts_with("eyJ") {
                sess.access_token = Some(unwrapped);
            } else if !unwrapped.is_empty() {
                // Treat raw non-JWT value as `__wrtoken` refresh token and immediately exchange it!
                sess.bootstrap_refresh_token = Some(unwrapped);
                sess.rotated_refresh_token = None;
            } else {
                return Err(WoltError::Validation("Empty token input".into()));
            }
        }

        if sess.bootstrap_refresh_token.is_some() {
            sess = self.refresh_session(&sess).await?;
        } else {
            self.sessions.save(&sess)?;
        }

        // Best-effort profile check to confirm the token works and grab display name.
        if let Some(ref at) = sess.access_token {
            if let Ok(name) = self
                .fetch_account_name(at, sess.web_client_id.as_deref().unwrap_or(""))
                .await
            {
                sess.account_name = name;
                self.sessions.save(&sess)?;
            }
        }

        self.status()
    }

    pub async fn get_valid_access_token(&self) -> Result<(String, String)> {
        let mut sess = self.sessions.load()?.ok_or(WoltError::NotAuthenticated)?;
        let client_id = sess.ensure_client_id();
        let now = chrono::Utc::now().timestamp();

        if let Some(ref at) = sess.access_token {
            let still_fresh = jwt_expiry_epoch(at)
                .map(|exp| exp - now > 120)
                .unwrap_or(true);
            if still_fresh {
                return Ok((at.clone(), client_id));
            }
        }

        if sess.has_any_refresh() {
            let refreshed = self.refresh_session(&sess).await?;
            let at = refreshed.access_token.ok_or(WoltError::SessionExpired)?;
            return Ok((at, client_id));
        }

        Err(WoltError::SessionExpired)
    }

    pub async fn refresh_session(&self, sess: &WoltSession) -> Result<WoltSession> {
        let candidates = sess.refresh_candidates();
        if candidates.is_empty() {
            return Err(WoltError::SessionExpired);
        }

        let url = format!(
            "{}/v1/wauth2/access_token",
            self.cfg.network.auth_api_base.trim_end_matches('/')
        );
        let client_id = sess
            .web_client_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        let mut last_err = WoltError::SessionExpired;
        for candidate in candidates {
            let headers = [
                ("app-language", self.cfg.general.language.as_str()),
                ("platform", "Web"),
                ("client-version", WOLT_CLIENT_VERSION),
                ("clientversionnumber", WOLT_CLIENT_VERSION),
                ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                ("x-wolt-web-clientid", client_id.as_str()),
                ("accept", "application/json"),
            ];
            let resp = self
                .transport
                .post_form_once(
                    &url,
                    &headers,
                    &[
                        ("grant_type", "refresh_token"),
                        ("refresh_token", candidate.as_str()),
                    ],
                )
                .await?;

            if resp.status == 400 || resp.status == 401 || resp.status == 403 {
                last_err = WoltError::SessionExpired;
                continue;
            }
            if resp.status >= 400 {
                last_err = WoltError::Api {
                    status: resp.status,
                    message: "Token refresh failed".into(),
                };
                continue;
            }

            let parsed: WauthTokenReply =
                serde_json::from_str(&resp.body).map_err(|e| WoltError::SchemaMismatch {
                    endpoint: "wauth2/access_token".into(),
                    detail: e.to_string(),
                })?;
            let access = parsed
                .access_token
                .or(parsed.access_token_camel)
                .ok_or_else(|| WoltError::SchemaMismatch {
                    endpoint: "wauth2/access_token".into(),
                    detail: "Missing access_token in refresh response".into(),
                })?;

            let mut updated = sess.clone();
            updated.access_token = Some(access);
            if let Some(new_rt) = parsed.refresh_token.or(parsed.refresh_token_camel) {
                // Keep bootstrap_refresh_token pinned; store latest rotation separately.
                updated.rotated_refresh_token = Some(new_rt);
            }
            self.sessions.save(&updated)?;
            return Ok(updated);
        }

        Err(last_err)
    }

    async fn fetch_account_name(
        &self,
        access_token: &str,
        client_id: &str,
    ) -> Result<Option<String>> {
        let url = format!(
            "{}/v1/user/me",
            self.cfg.network.restaurant_api_base.trim_end_matches('/')
        );
        let auth = format!("Bearer {access_token}");
        let resp = self
            .transport
            .get(
                &url,
                &[
                    ("authorization", auth.as_str()),
                    ("app-language", self.cfg.general.language.as_str()),
                    ("platform", "Web"),
                    ("client-version", WOLT_CLIENT_VERSION),
                    ("clientversionnumber", WOLT_CLIENT_VERSION),
                    ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                    ("x-wolt-web-clientid", client_id),
                    ("accept", "application/json"),
                ],
            )
            .await?;
        if resp.status == 401 || resp.status == 403 {
            return Err(WoltError::SessionExpired);
        }
        if resp.status >= 400 {
            return Ok(None);
        }
        let v: Value = serde_json::from_str(&resp.body).unwrap_or(Value::Null);
        let first = v.get("first_name").and_then(|x| x.as_str()).unwrap_or("");
        let last = v.get("last_name").and_then(|x| x.as_str()).unwrap_or("");
        let full = format!("{first} {last}").trim().to_string();
        if !full.is_empty() {
            return Ok(Some(full));
        }
        Ok(v.get("email").and_then(|x| x.as_str()).map(String::from))
    }
}

fn open_system_browser(url: &str) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().map(|_| ())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
    }
}
