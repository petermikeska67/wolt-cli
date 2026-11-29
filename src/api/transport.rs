use crate::config::{validate_https_or_loopback, NetworkConfig};
use crate::errors::{Result, WoltError};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Client;
use serde::Serialize;
use std::time::Duration;

pub const WOLT_CLIENT_VERSION: &str = "1.16.79";
pub const WOLT_SESSION_SENTINEL: &str = "no-analytics-consent";

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

#[derive(Clone)]
pub struct HttpTransport {
    client: Client,
    retry_attempts: u32,
}

impl HttpTransport {
    pub fn new(cfg: &NetworkConfig) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_seconds))
            .user_agent("woltctl/0.1 (Linux consumer CLI)")
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| WoltError::Network(format!("Failed building HTTP client: {e}")))?;
        Ok(Self {
            client,
            retry_attempts: cfg.retry_attempts,
        })
    }

    pub async fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        self.send(reqwest::Method::GET, url, headers, None, true)
            .await
    }

    pub async fn post_json_idempotent<T: Serialize>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &T,
    ) -> Result<HttpResponse> {
        let json = serde_json::to_string(body)
            .map_err(|e| WoltError::Network(format!("Serialize failed: {e}")))?;
        self.send(
            reqwest::Method::POST,
            url,
            headers,
            Some(("application/json", json)),
            true,
        )
        .await
    }

    /// Non-idempotent POST (e.g. basket write or order submission): NEVER blindly retried!
    pub async fn post_json_once<T: Serialize>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &T,
    ) -> Result<HttpResponse> {
        let json = serde_json::to_string(body)
            .map_err(|e| WoltError::Network(format!("Serialize failed: {e}")))?;
        self.send(
            reqwest::Method::POST,
            url,
            headers,
            Some(("application/json", json)),
            false,
        )
        .await
    }

    pub async fn post_form_once(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        pairs: &[(&str, &str)],
    ) -> Result<HttpResponse> {
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(pairs)
            .finish();
        self.send(
            reqwest::Method::POST,
            url,
            headers,
            Some(("application/x-www-form-urlencoded", encoded)),
            false,
        )
        .await
    }

    async fn send(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<(&str, String)>,
        allow_retry: bool,
    ) -> Result<HttpResponse> {
        validate_https_or_loopback("request_url", url)?;
        let max_attempts = if allow_retry {
            self.retry_attempts.max(1)
        } else {
            1
        };

        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let mut req = self.client.request(method.clone(), url);

            for (k, v) in headers {
                let name = HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| WoltError::Network(format!("Invalid header `{k}`: {e}")))?;
                let val = HeaderValue::from_str(v).map_err(|e| {
                    WoltError::Network(format!("Invalid header value for `{k}`: {e}"))
                })?;
                req = req.header(name, val);
            }

            if let Some((ct, ref payload)) = body {
                req = req
                    .header(reqwest::header::CONTENT_TYPE, ct)
                    .body(payload.clone());
            }

            // Never log headers or body payloads that may include tokens.
            tracing::debug!(method = %method, url = %url, attempt, "HTTP request");

            match req.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let resp_headers = resp.headers().clone();
                    let text = resp
                        .text()
                        .await
                        .map_err(|e| WoltError::Network(format!("Failed reading response: {e}")))?;

                    if status == 429 {
                        let ra = parse_retry_after(
                            resp_headers
                                .get(reqwest::header::RETRY_AFTER)
                                .and_then(|v| v.to_str().ok()),
                        );
                        if allow_retry && attempt < max_attempts {
                            let delay = ra.unwrap_or_else(|| backoff_secs(attempt)).min(30);
                            tracing::warn!(status, delay_secs = delay, "rate limited, backing off");
                            tokio::time::sleep(Duration::from_secs(delay)).await;
                            continue;
                        }
                        return Err(WoltError::rate_limited(ra));
                    }

                    if allow_retry && (500..=599).contains(&status) && attempt < max_attempts {
                        let delay = backoff_secs(attempt);
                        tracing::warn!(status, delay_secs = delay, "server error, retrying");
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                        continue;
                    }

                    return Ok(HttpResponse {
                        status,
                        headers: resp_headers,
                        body: text,
                    });
                }
                Err(e) => {
                    if allow_retry && attempt < max_attempts && (e.is_timeout() || e.is_connect()) {
                        let delay = backoff_secs(attempt);
                        tracing::warn!(delay_secs = delay, "network error, retrying: {e}");
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                        continue;
                    }
                    return Err(WoltError::Network(e.to_string()));
                }
            }
        }
    }
}

fn backoff_secs(attempt: u32) -> u64 {
    2u64.saturating_pow(attempt.saturating_sub(1)).min(16)
}

pub fn parse_retry_after(raw: Option<&str>) -> Option<u64> {
    let val = raw?.trim();
    val.parse::<u64>().ok().map(|s| s.max(1))
}
