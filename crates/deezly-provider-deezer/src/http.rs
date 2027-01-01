//! Bounded, sanitised HTTP transport with retry and host checks.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal transport helpers in a private module; pub would trip unreachable_pub"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use deezly_domain::error::ProviderError;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, Method, Response, StatusCode, Url};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::config::{ConfigError, DeezerConfig, is_loopback};
use crate::error::DeezerError;
use crate::rate_limit::RateLimiter;

/// Browser-like User-Agent used by the verified web endpoints.
pub(crate) const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const MAX_ATTEMPTS: u32 = 3;
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
const BASE_BACKOFF_MS: u64 = 250;

/// Which HTTP error mapping applies to a non-success response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ErrorDomain {
    /// Web gateway with session semantics: 401/403 means expired session.
    Gateway,
    /// Public API: 401/403 maps to `AuthExpired` for the public request
    /// contract; the caller does not clear the stored authenticated session.
    Public,
    /// Media licence endpoint and CDN: no session semantics; 4xx/5xx are
    /// unavailable unless rate limiting is indicated.
    Media,
}

/// One request template, logged without URL query or headers.
pub(crate) struct HttpRequestTemplate {
    pub(crate) method: Method,
    pub(crate) url: Url,
    pub(crate) headers: Vec<(HeaderName, HeaderValue)>,
    pub(crate) body: Option<Zeroizing<String>>,
    pub(crate) log_path: &'static str,
    pub(crate) idempotent: bool,
}

/// HTTP transport with a shared rate limiter and bounded retries.
pub(crate) struct Transport {
    client: Arc<Client>,
    config: DeezerConfig,
    limiter: Arc<RateLimiter>,
    allowed_origins: Vec<Url>,
}

impl Transport {
    /// Builds the HTTP client from the provider timeouts.
    ///
    /// Redirects are disabled, no cookie store is enabled, and request headers
    /// are never logged.
    pub(crate) fn new(config: &DeezerConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(BROWSER_USER_AGENT)
            .build()
            .map_err(|error| DeezerError::transport(&error).into_network())?;
        let allowed_origins = vec![
            config.gateway_url().map_err(config_error)?,
            config.public_api_url().map_err(config_error)?,
            config.media_url().map_err(config_error)?,
        ];
        Ok(Self {
            client: Arc::new(client),
            config: config.clone(),
            limiter: Arc::new(RateLimiter::new(1, 5)),
            allowed_origins,
        })
    }

    /// Shares the configured HTTP client with CDN range requests.
    pub(crate) fn shared_client(&self) -> Arc<Client> {
        Arc::clone(&self.client)
    }

    /// Sends an API request, retrying idempotent reads on 429/503.
    pub(crate) async fn send(
        &self,
        template: &HttpRequestTemplate,
        cancel: &CancellationToken,
    ) -> Result<Response, ProviderError> {
        self.send_inner(template, cancel, false).await
    }

    /// Sends an asset request allowed by the CDN/asset host policy, retrying
    /// idempotent reads on 429/503 through the shared rate limiter.
    pub(crate) async fn send_asset(
        &self,
        template: &HttpRequestTemplate,
        cancel: &CancellationToken,
    ) -> Result<Response, ProviderError> {
        self.send_inner(template, cancel, true).await
    }

    async fn send_inner(
        &self,
        template: &HttpRequestTemplate,
        cancel: &CancellationToken,
        asset: bool,
    ) -> Result<Response, ProviderError> {
        let allowed = if asset {
            self.config.asset_url_allowed(&template.url)
        } else {
            self.allowed_origins
                .iter()
                .any(|origin| ensure_allowed_url(&template.url, origin).is_ok())
        };
        if !allowed {
            return Err(DeezerError::ResponseMismatch {
                detail: "request URL is outside the configured endpoint",
            }
            .into_invalid());
        }
        let host = template.url.host_str().unwrap_or("unknown").to_owned();
        let mut attempt = 1_u32;
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::cancelled());
            }
            self.limiter.acquire(cancel).await?;
            let started = Instant::now();
            let request = build_request(&self.client, template)?;
            let response = tokio::select! {
                result = self.client.execute(request) => match result {
                    Ok(response) => response,
                    Err(error) => {
                        let kind = DeezerError::transport_kind(&error);
                        tracing::warn!(
                            method = %template.method,
                            host = %host,
                            path = template.log_path,
                            attempt,
                            error = kind,
                            "deezer request failed"
                        );
                        return Err(DeezerError::transport(&error).into_network());
                    }
                },
                () = cancel.cancelled() => {
                    tracing::debug!(
                        method = %template.method,
                        host = %host,
                        path = template.log_path,
                        attempt,
                        "deezer request cancelled"
                    );
                    return Err(ProviderError::cancelled());
                }
            };
            let status = response.status();
            tracing::debug!(
                method = %template.method,
                host = %host,
                path = template.log_path,
                status = status.as_u16(),
                attempt,
                elapsed_ms = started.elapsed().as_millis(),
                "deezer request completed"
            );
            let retryable = template.idempotent
                && attempt < MAX_ATTEMPTS
                && matches!(
                    status,
                    StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
                );
            if retryable {
                let delay = retry_delay(&response, attempt);
                drop(response);
                sleep_or_cancel(delay, cancel).await?;
                attempt += 1;
                continue;
            }
            return Ok(response);
        }
    }
}

fn build_request(
    client: &Client,
    template: &HttpRequestTemplate,
) -> Result<reqwest::Request, ProviderError> {
    let mut builder = client
        .request(template.method.clone(), template.url.clone())
        .headers(HeaderMap::from_iter(template.headers.iter().cloned()));
    if let Some(body) = &template.body {
        builder = builder.body(body.as_str().to_owned());
    }
    builder.build().map_err(|_| {
        DeezerError::ResponseMismatch {
            detail: "request could not be built",
        }
        .into_invalid()
    })
}

fn retry_delay(response: &Response, attempt: u32) -> Duration {
    let retry_after = parse_retry_after(response.headers());
    let exponent = attempt.saturating_sub(1).min(4);
    let base_ms = BASE_BACKOFF_MS.saturating_mul(1_u64 << exponent);
    let jitter_bound = (base_ms / 2).max(1);
    let jitter = rand::random_range(0..jitter_bound);
    compute_retry_delay(retry_after, attempt, jitter)
}

/// Computes a retry wait from an optional `Retry-After` delay and a bounded
/// jittered exponential backoff (base 250 ms, exponent capped at 4).
fn compute_retry_delay(retry_after: Option<Duration>, attempt: u32, jitter_ms: u64) -> Duration {
    if let Some(delay) = retry_after {
        return delay.min(MAX_RETRY_AFTER);
    }
    let exponent = attempt.saturating_sub(1).min(4);
    let base_ms = BASE_BACKOFF_MS.saturating_mul(1_u64 << exponent);
    let jitter_bound = (base_ms / 2).max(1);
    Duration::from_millis(base_ms.saturating_add(jitter_ms % jitter_bound))
}

async fn sleep_or_cancel(delay: Duration, cancel: &CancellationToken) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::cancelled());
    }
    if delay.is_zero() {
        return Ok(());
    }
    tokio::select! {
        () = tokio::time::sleep(delay) => Ok(()),
        () = cancel.cancelled() => Err(ProviderError::cancelled()),
    }
}

/// Parses `Retry-After` seconds and caps the wait at 30 seconds.
pub(crate) fn parse_retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    let seconds: u64 = value.parse().ok()?;
    Some(Duration::from_secs(seconds).min(MAX_RETRY_AFTER))
}

/// Maps a non-success HTTP response to the closed provider error set.
pub(crate) fn status_error(
    status: StatusCode,
    headers: &HeaderMap,
    domain: ErrorDomain,
) -> ProviderError {
    let code = status.as_u16();
    let error = DeezerError::HttpStatus { status: code };
    let retry_after = parse_retry_after(headers);
    match (domain, code) {
        (ErrorDomain::Gateway | ErrorDomain::Public, 401 | 403) => error.into_auth(),
        (_, 429) => error.into_rate_limited(retry_after),
        (_, 503) if retry_after.is_some() => error.into_rate_limited(retry_after),
        _ => error.into_unavailable(),
    }
}

/// Reads a bounded response body, cancelling while chunks arrive.
pub(crate) async fn read_bytes_bounded(
    mut response: Response,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, ProviderError> {
    let mut bytes = Vec::new();
    loop {
        let chunk = tokio::select! {
            result = response.chunk() => result,
            () = cancel.cancelled() => return Err(ProviderError::cancelled()),
        };
        let Some(chunk) = chunk.map_err(|error| DeezerError::transport(&error).into_network())?
        else {
            break;
        };
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DeezerError::TooLarge.into_invalid());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Reads a bounded JSON response body, cancelling while chunks arrive.
pub(crate) async fn read_json_bounded(
    response: Response,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<Value, ProviderError> {
    let bytes = Zeroizing::new(read_bytes_bounded(response, max_bytes, cancel).await?);
    serde_json::from_slice(&bytes).map_err(|_| DeezerError::InvalidJson.into_invalid())
}

/// Validates that a request URL stays on the configured origin and is HTTPS
/// or a loopback test endpoint, without user information.
pub(crate) fn ensure_allowed_url(url: &Url, configured: &Url) -> Result<(), ProviderError> {
    let same_origin = url.scheme() == configured.scheme()
        && url.host_str() == configured.host_str()
        && url.port_or_known_default() == configured.port_or_known_default();
    let allowed_scheme = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(url));
    let safe_parts = url.username().is_empty() && url.password().is_none();
    if same_origin && allowed_scheme && safe_parts {
        Ok(())
    } else {
        Err(DeezerError::ResponseMismatch {
            detail: "request URL is outside the configured endpoint",
        }
        .into_invalid())
    }
}

/// Converts a configuration parse error into a sanitised provider error.
pub(crate) fn config_error(error: ConfigError) -> ProviderError {
    ProviderError::invalid_content(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_domain::error::ProviderErrorKind;
    use reqwest::header::HeaderValue;

    #[test]
    fn retry_after_seconds_are_parsed_and_capped() {
        let mut headers = HeaderMap::new();
        assert!(parse_retry_after(&headers).is_none());
        headers.insert(RETRY_AFTER, HeaderValue::from_static("17"));
        assert_eq!(parse_retry_after(&headers), Some(Duration::from_secs(17)));
        headers.insert(RETRY_AFTER, HeaderValue::from_static("120"));
        assert_eq!(parse_retry_after(&headers), Some(Duration::from_secs(30)));
        headers.insert(RETRY_AFTER, HeaderValue::from_static("Wed, 21 Oct 2015"));
        assert!(parse_retry_after(&headers).is_none());
    }

    #[test]
    fn status_mapping_respects_domain_and_retry_after() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("9"));
        let error = status_error(StatusCode::UNAUTHORIZED, &headers, ErrorDomain::Gateway);
        assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
        let error = status_error(StatusCode::FORBIDDEN, &headers, ErrorDomain::Public);
        assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
        let error = status_error(StatusCode::UNAUTHORIZED, &headers, ErrorDomain::Media);
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        let error = status_error(StatusCode::FORBIDDEN, &headers, ErrorDomain::Media);
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        let error = status_error(StatusCode::TOO_MANY_REQUESTS, &headers, ErrorDomain::Public);
        assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
        assert_eq!(error.retry_after(), Some(Duration::from_secs(9)));
        let error = status_error(
            StatusCode::SERVICE_UNAVAILABLE,
            &headers,
            ErrorDomain::Gateway,
        );
        assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
        let error = status_error(
            StatusCode::SERVICE_UNAVAILABLE,
            &HeaderMap::new(),
            ErrorDomain::Gateway,
        );
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        let error = status_error(
            StatusCode::NOT_FOUND,
            &HeaderMap::new(),
            ErrorDomain::Public,
        );
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    }

    #[test]
    fn retry_delay_honours_retry_after_and_bounds_backoff() {
        assert_eq!(
            compute_retry_delay(Some(Duration::from_secs(120)), 1, 0),
            Duration::from_secs(30)
        );
        assert_eq!(
            compute_retry_delay(Some(Duration::from_secs(2)), 1, 0),
            Duration::from_secs(2)
        );
        assert_eq!(
            compute_retry_delay(None, 1, 0),
            Duration::from_millis(BASE_BACKOFF_MS)
        );
        assert_eq!(
            compute_retry_delay(None, 1, 124),
            Duration::from_millis(BASE_BACKOFF_MS + 124)
        );
        assert_eq!(
            compute_retry_delay(None, 2, 0),
            Duration::from_millis(BASE_BACKOFF_MS * 2)
        );
        assert_eq!(
            compute_retry_delay(None, 10, 0),
            Duration::from_millis(BASE_BACKOFF_MS * 16)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sleep_or_cancel_waits_requested_delay_and_honours_cancellation() {
        let cancel = CancellationToken::new();
        let started = tokio::time::Instant::now();
        sleep_or_cancel(Duration::from_millis(250), &cancel)
            .await
            .expect("sleep");
        assert!(started.elapsed() >= Duration::from_millis(250));
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let error = sleep_or_cancel(Duration::from_secs(30), &cancelled)
            .await
            .expect_err("cancelled");
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        assert!(error.to_string().contains("cancel"));
    }

    #[tokio::test]
    async fn transport_rejects_urls_outside_configured_endpoints() {
        let config = DeezerConfig::new(
            "http://127.0.0.1:1/ajax/gw-light.php",
            "http://127.0.0.1:2",
            "https://media.deezer.com/v1/get_url",
        )
        .expect("loopback config");
        let transport = Transport::new(&config).expect("transport");
        let template = HttpRequestTemplate {
            method: Method::GET,
            url: Url::parse("https://evil.test/escape").expect("foreign URL"),
            headers: Vec::new(),
            body: None,
            log_path: "/escape",
            idempotent: true,
        };
        let error = transport
            .send(&template, &CancellationToken::new())
            .await
            .expect_err("foreign URL");
        assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
        let asset_error = transport
            .send_asset(&template, &CancellationToken::new())
            .await
            .expect_err("foreign asset URL");
        assert_eq!(asset_error.kind(), ProviderErrorKind::InvalidContent);
    }

    #[test]
    fn url_check_rejects_foreign_origins_and_http_remote_hosts() {
        let configured = Url::parse("https://api.deezer.com").expect("configured URL");
        let good = Url::parse("https://api.deezer.com/search").expect("good URL");
        ensure_allowed_url(&good, &configured).expect("same origin");
        let foreign = Url::parse("https://evil.test/search").expect("foreign URL");
        assert!(ensure_allowed_url(&foreign, &configured).is_err());
        let plain = Url::parse("http://api.deezer.com/search").expect("plain URL");
        assert!(ensure_allowed_url(&plain, &configured).is_err());
        let local_config = Url::parse("http://127.0.0.1:8080").expect("local config");
        let local = Url::parse("http://127.0.0.1:8080/search").expect("local URL");
        ensure_allowed_url(&local, &local_config).expect("loopback http");
    }
}
