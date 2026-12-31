//! HTTP client and rate limiter for the isolated Deezer probe.
//! Product policy for pacing (ADR 0015): 1 request/s sustained, burst 5,
//! shared by public API, gateway, media and web-player bundle calls. CDN
//! byte-range reads are outside the bucket and sequential (one in flight).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Browser-like User-Agent used for Deezer web endpoints.
pub const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Token-bucket rate limiter (sustained 1 request/s, burst 5).
pub struct RateLimiter {
    rate_per_second: f64,
    burst: f64,
    state: Mutex<BucketState>,
}

struct BucketState {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    /// Creates a limiter with the given sustained rate and burst size.
    pub fn new(rate_per_second: f64, burst: f64) -> Self {
        Self {
            rate_per_second,
            burst,
            state: Mutex::new(BucketState {
                tokens: burst,
                last: Instant::now(),
            }),
        }
    }

    /// Waits until one token is available, then consumes it.
    pub async fn acquire(&self) {
        loop {
            let wait = {
                let mut state = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(state.last).as_secs_f64();
                state.tokens = (state.tokens + elapsed * self.rate_per_second).min(self.burst);
                state.last = now;
                if state.tokens >= 1.0 {
                    state.tokens -= 1.0;
                    None
                } else {
                    Some(Duration::from_secs_f64(
                        (1.0 - state.tokens) / self.rate_per_second,
                    ))
                }
            };
            match wait {
                None => return,
                Some(delay) => tokio::time::sleep(delay).await,
            }
        }
    }
}

/// Shared probe rate limiter (product policy: 1 request/s, burst 5).
pub fn probe_rate_limiter() -> Arc<RateLimiter> {
    Arc::new(RateLimiter::new(1.0, 5.0))
}

/// Builds the probe client: HTTPS only, no redirects, bounded timeouts, no
/// cookie store (the ARL cookie is attached explicitly per gateway call).
pub fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent(BROWSER_USER_AGENT)
        .build()
        .map_err(|_| "could not build the HTTPS client".to_string())
}

/// Maps a transport error to a category without its URL (URLs contain
/// tokens or signatures and must never be printed).
pub fn transport_kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_redirect() {
        "redirect"
    } else if error.is_decode() {
        "decode"
    } else if error.is_body() {
        "body"
    } else if error.is_request() {
        "request"
    } else {
        "other"
    }
}

/// Checks that a parsed URL is HTTPS on an allowed Deezer host.
pub fn allowed_deezer_host(url: &reqwest::Url) -> Option<String> {
    if url.scheme() != "https" || url.port().is_some_and(|port| port != 443) {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if host == "deezer.com" || host.ends_with(".deezer.com") {
        Some(host)
    } else {
        None
    }
}

/// Reason a parsed URL is not an allowed Deezer CDN or public asset URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdnHostRejection {
    Scheme,
    Port,
    Userinfo,
    Host,
}

impl CdnHostRejection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Scheme => "scheme_not_https",
            Self::Port => "non_default_port",
            Self::Userinfo => "userinfo",
            Self::Host => "host_not_deezer_cdn",
        }
    }
}

/// Checks an HTTPS URL on a Deezer-owned CDN or public asset host
/// (`deezer.com` or `dzcdn.net` hosts and subdomains), without userinfo.
pub fn classify_cdn_url(url: &reqwest::Url) -> Result<String, CdnHostRejection> {
    if url.scheme() != "https" {
        return Err(CdnHostRejection::Scheme);
    }
    if url.port().is_some_and(|port| port != 443) {
        return Err(CdnHostRejection::Port);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(CdnHostRejection::Userinfo);
    }
    let host = url
        .host_str()
        .ok_or(CdnHostRejection::Host)?
        .to_ascii_lowercase();
    if host == "deezer.com"
        || host.ends_with(".deezer.com")
        || host == "dzcdn.net"
        || host.ends_with(".dzcdn.net")
    {
        Ok(host)
    } else {
        Err(CdnHostRejection::Host)
    }
}

/// Checks that a parsed URL is HTTPS on a Deezer-owned CDN or public asset
/// host (`deezer.com` or `dzcdn.net` hosts and subdomains), without userinfo.
pub fn allowed_cdn_host(url: &reqwest::Url) -> Option<String> {
    classify_cdn_url(url).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn rate_limiter_allows_burst_then_paces() {
        let limiter = RateLimiter::new(1.0, 2.0);
        limiter.acquire().await;
        limiter.acquire().await;
        let start = Instant::now();
        limiter.acquire().await;
        assert!(start.elapsed() >= Duration::from_secs(1));
    }

    #[test]
    fn host_allowlist_accepts_only_https_deezer_hosts() {
        let allowed = reqwest::Url::parse("https://media.deezer.com/v1/get_url").expect("url");
        assert_eq!(
            allowed_deezer_host(&allowed),
            Some("media.deezer.com".to_string())
        );
        let root = reqwest::Url::parse("https://deezer.com/").expect("url");
        assert_eq!(allowed_deezer_host(&root), Some("deezer.com".to_string()));
        assert_eq!(
            allowed_deezer_host(
                &reqwest::Url::parse("https://deezer.com.example.test/").expect("url")
            ),
            None
        );
        assert_eq!(
            allowed_deezer_host(&reqwest::Url::parse("http://media.deezer.com/").expect("url")),
            None
        );
        assert_eq!(
            allowed_deezer_host(
                &reqwest::Url::parse("https://media.deezer.com:8443/").expect("url")
            ),
            None
        );
        assert_eq!(
            allowed_deezer_host(&reqwest::Url::parse("https://cdn.dzcdn.net/").expect("url")),
            None
        );
        assert_eq!(
            allowed_cdn_host(
                &reqwest::Url::parse("https://cdns-images.dzcdn.net/app-web.js").expect("url")
            ),
            Some("cdns-images.dzcdn.net".to_string())
        );
        assert_eq!(
            allowed_cdn_host(&reqwest::Url::parse("https://example.test/app-web.js").expect("url")),
            None
        );
    }

    #[test]
    fn cdn_allowlist_accepts_deezer_and_dzcdn_hosts_only() {
        for url in [
            "https://cdns-content.deezer.com/file.mp3?token=abc",
            "https://e-cdns-proxy-3.dzcdn.net/mobile/1/key",
            "https://f-cdnt-stream.dzcdn.net/media/file",
            "https://dzcdn.net/",
        ] {
            let parsed = reqwest::Url::parse(url).expect("url");
            assert!(allowed_cdn_host(&parsed).is_some(), "url={url}");
        }
        let rejected = |url: &str, expected: CdnHostRejection| {
            let parsed = reqwest::Url::parse(url).expect("url");
            assert_eq!(classify_cdn_url(&parsed), Err(expected), "url={url}");
            assert!(allowed_cdn_host(&parsed).is_none(), "url={url}");
        };
        rejected(
            "http://e-cdns-proxy-3.dzcdn.net/mobile/1/key",
            CdnHostRejection::Scheme,
        );
        rejected(
            "https://e-cdns-proxy-3.dzcdn.net:8443/file.mp3",
            CdnHostRejection::Port,
        );
        rejected(
            "https://user:pass@e-cdns-proxy-3.dzcdn.net/file.mp3",
            CdnHostRejection::Userinfo,
        );
        rejected(
            "https://e-cdns-proxy-3.dzcdn.net@evil.test/file.mp3",
            CdnHostRejection::Userinfo,
        );
        for url in [
            "https://example.test/file.mp3",
            "https://dzcdn.net.evil.test/file.mp3",
            "https://notdzcdn.net/file.mp3",
        ] {
            rejected(url, CdnHostRejection::Host);
        }
    }
}
