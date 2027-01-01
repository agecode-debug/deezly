//! Provider configuration and endpoint allowlist.
//!
//! Production defaults are the HTTPS endpoints verified by the M3 live gate.
//! Tests may inject loopback endpoints only; any remote non-default endpoint is
//! rejected before a client is built.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal constants and helpers in a private module; pub would trip unreachable_pub"
)]

use std::time::Duration;

use reqwest::Url;

/// Verified Deezer web gateway URL.
pub(crate) const DEFAULT_GATEWAY_URL: &str = "https://www.deezer.com/ajax/gw-light.php";
/// Verified Deezer public API root (no cookies).
pub(crate) const DEFAULT_PUBLIC_API_URL: &str = "https://api.deezer.com";
/// Verified Deezer media licence endpoint.
pub(crate) const DEFAULT_MEDIA_URL: &str = "https://media.deezer.com/v1/get_url";
/// Public web-player page that references and serves the runtime key bundle.
pub(crate) const DEFAULT_WEB_PLAYER_URL: &str = "https://www.deezer.com/en/channels/explore/";
/// Public SHA-256 fingerprint of the verified runtime key (M3 live gate).
pub(crate) const DEFAULT_KEY_FINGERPRINT: &str =
    "344c298a78853048c64a104b5265badf0fbe6fdab047670bb5889bf742cbdaf0";

/// Connect timeout fixed by ADR 0003 and ADR 0015.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Total request timeout fixed by ADR 0003 and ADR 0015.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Configuration error for an endpoint outside the allowed set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The endpoint is not a valid URL or the stored URL cannot be parsed.
    #[error("{endpoint} endpoint must be a valid URL")]
    InvalidUrl {
        /// Endpoint label (`gateway`, `public_api`, `media`).
        endpoint: &'static str,
    },
    /// The endpoint carries a query, fragment, or user information.
    #[error("{endpoint} endpoint must not contain a query, fragment, or user information")]
    UnsafeUrlParts {
        /// Endpoint label.
        endpoint: &'static str,
    },
    /// The endpoint is neither the verified default nor a loopback test URL.
    #[error("{endpoint} endpoint is outside the allowed Deezer hosts")]
    UnsupportedHost {
        /// Endpoint label.
        endpoint: &'static str,
    },
    /// A key-fingerprint override was requested outside a loopback test setup.
    #[error("{option} override is only allowed for loopback test endpoints")]
    TestOnlyOverride {
        /// Option label.
        option: &'static str,
    },
    /// The expected key fingerprint is not 64 hexadecimal characters.
    #[error("expected key fingerprint must be 64 hexadecimal characters")]
    InvalidFingerprint,
}

/// Deezer provider endpoints and timeouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeezerConfig {
    pub(crate) gateway_url: String,
    pub(crate) public_api_url: String,
    pub(crate) media_url: String,
    pub(crate) web_player_url: String,
    pub(crate) expected_key_fingerprint: String,
    pub(crate) connect_timeout: Duration,
    pub(crate) request_timeout: Duration,
}

impl Default for DeezerConfig {
    fn default() -> Self {
        Self {
            gateway_url: DEFAULT_GATEWAY_URL.to_owned(),
            public_api_url: DEFAULT_PUBLIC_API_URL.to_owned(),
            media_url: DEFAULT_MEDIA_URL.to_owned(),
            web_player_url: DEFAULT_WEB_PLAYER_URL.to_owned(),
            expected_key_fingerprint: DEFAULT_KEY_FINGERPRINT.to_owned(),
            connect_timeout: CONNECT_TIMEOUT,
            request_timeout: REQUEST_TIMEOUT,
        }
    }
}

impl DeezerConfig {
    /// Creates a configuration from explicit endpoints.
    ///
    /// Each endpoint must be the verified HTTPS default or a loopback HTTP/HTTPS
    /// URL used by local mock tests. Remote custom hosts are refused.
    pub fn new(
        gateway_url: &str,
        public_api_url: &str,
        media_url: &str,
    ) -> Result<Self, ConfigError> {
        let default = Self::default();
        let gateway = parse_endpoint(gateway_url, "gateway")?;
        let public_api = parse_endpoint(public_api_url, "public_api")?;
        let media = parse_endpoint(media_url, "media")?;
        let default_gateway = parse_endpoint(&default.gateway_url, "gateway")?;
        let default_public = parse_endpoint(&default.public_api_url, "public_api")?;
        let default_media = parse_endpoint(&default.media_url, "media")?;
        validate_endpoint(&gateway, &default_gateway, "gateway")?;
        validate_endpoint(&public_api, &default_public, "public_api")?;
        validate_endpoint(&media, &default_media, "media")?;
        Ok(Self {
            gateway_url: gateway_url.to_owned(),
            public_api_url: public_api_url.to_owned(),
            media_url: media_url.to_owned(),
            web_player_url: default.web_player_url,
            expected_key_fingerprint: default.expected_key_fingerprint,
            connect_timeout: default.connect_timeout,
            request_timeout: default.request_timeout,
        })
    }

    /// Overrides the web-player page used to discover the runtime key bundle.
    ///
    /// Only the verified HTTPS page or a loopback test URL is accepted.
    pub fn with_web_player_url(mut self, web_player_url: &str) -> Result<Self, ConfigError> {
        let parsed = parse_endpoint(web_player_url, "web_player")?;
        let default = parse_endpoint(DEFAULT_WEB_PLAYER_URL, "web_player")?;
        validate_endpoint(&parsed, &default, "web_player")?;
        web_player_url.clone_into(&mut self.web_player_url);
        Ok(self)
    }

    /// Overrides the pinned SHA-256 key fingerprint for synthetic tests.
    ///
    /// Refused unless all provider endpoints are loopback test endpoints; the
    /// production fingerprint cannot be changed by configuration.
    pub fn with_expected_key_fingerprint(mut self, fingerprint: &str) -> Result<Self, ConfigError> {
        if !self.is_loopback_test() {
            return Err(ConfigError::TestOnlyOverride {
                option: "expected key fingerprint",
            });
        }
        let normalized = fingerprint.trim().to_ascii_lowercase();
        if normalized.len() != 64 || !normalized.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ConfigError::InvalidFingerprint);
        }
        self.expected_key_fingerprint = normalized;
        Ok(self)
    }

    /// Overrides the connect and total request timeouts (useful for tests).
    #[must_use]
    pub const fn with_timeouts(
        mut self,
        connect_timeout: Duration,
        request_timeout: Duration,
    ) -> Self {
        self.connect_timeout = connect_timeout;
        self.request_timeout = request_timeout;
        self
    }

    /// Parses the configured gateway URL.
    pub(crate) fn gateway_url(&self) -> Result<Url, ConfigError> {
        parse_endpoint(&self.gateway_url, "gateway")
    }

    /// Parses the configured public API root.
    pub(crate) fn public_api_url(&self) -> Result<Url, ConfigError> {
        parse_endpoint(&self.public_api_url, "public_api")
    }

    /// Parses the configured media endpoint.
    pub(crate) fn media_url(&self) -> Result<Url, ConfigError> {
        parse_endpoint(&self.media_url, "media")
    }

    /// Parses the configured web-player page.
    pub(crate) fn web_player_url(&self) -> Result<Url, ConfigError> {
        parse_endpoint(&self.web_player_url, "web_player")
    }

    /// Returns the pinned key fingerprint, overridable only in loopback tests.
    pub(crate) fn expected_key_fingerprint(&self) -> &str {
        &self.expected_key_fingerprint
    }

    /// True when the three service endpoints are loopback test endpoints.
    pub(crate) fn is_loopback_test(&self) -> bool {
        let (Ok(gateway), Ok(public), Ok(media)) =
            (self.gateway_url(), self.public_api_url(), self.media_url())
        else {
            return false;
        };
        is_loopback(&gateway) && is_loopback(&public) && is_loopback(&media)
    }

    /// Accepts HTTPS Deezer-owned CDN/asset hosts in production, or loopback
    /// HTTP(S) URLs when the provider is configured for mock tests.
    pub(crate) fn asset_url_allowed(&self, url: &Url) -> bool {
        if url.username().is_empty() && url.password().is_none() && url.fragment().is_none() {
            if self.is_loopback_test() {
                return matches!(url.scheme(), "http" | "https") && is_loopback(url);
            }
            if url.scheme() == "https" && url.port_or_known_default() == Some(443) {
                let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
                return host == "deezer.com"
                    || host.ends_with(".deezer.com")
                    || host == "dzcdn.net"
                    || host.ends_with(".dzcdn.net");
            }
        }
        false
    }
}

fn parse_endpoint(raw: &str, endpoint: &'static str) -> Result<Url, ConfigError> {
    let url = Url::parse(raw).map_err(|_| ConfigError::InvalidUrl { endpoint })?;
    if url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ConfigError::UnsafeUrlParts { endpoint });
    }
    Ok(url)
}

fn validate_endpoint(url: &Url, default: &Url, endpoint: &'static str) -> Result<(), ConfigError> {
    if url == default {
        return Ok(());
    }
    if is_loopback(url) && matches!(url.scheme(), "http" | "https") {
        return Ok(());
    }
    Err(ConfigError::UnsupportedHost { endpoint })
}

pub(crate) fn is_loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1" | "[::1]"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_the_verified_endpoints_and_timeouts() {
        let config = DeezerConfig::default();
        assert_eq!(config.gateway_url, DEFAULT_GATEWAY_URL);
        assert_eq!(config.public_api_url, DEFAULT_PUBLIC_API_URL);
        assert_eq!(config.media_url, DEFAULT_MEDIA_URL);
        assert_eq!(config.web_player_url, DEFAULT_WEB_PLAYER_URL);
        assert_eq!(config.expected_key_fingerprint, DEFAULT_KEY_FINGERPRINT);
        assert_eq!(config.connect_timeout, Duration::from_secs(5));
        assert_eq!(config.request_timeout, Duration::from_secs(20));
        assert_eq!(
            config.gateway_url().expect("default gateway").as_str(),
            DEFAULT_GATEWAY_URL
        );
        assert!(!config.is_loopback_test());
    }

    #[test]
    fn loopback_endpoints_are_accepted_for_tests() {
        let config = DeezerConfig::new(
            "http://127.0.0.1:1234/ajax/gw-light.php",
            "http://127.0.0.1:5678",
            "http://127.0.0.1:1234/v1/get_url",
        )
        .expect("loopback config");
        assert_eq!(config.gateway_url().expect("gateway").port(), Some(1234));
        assert_eq!(config.public_api_url().expect("public").port(), Some(5678));
        assert!(config.is_loopback_test());
        let config = config
            .with_web_player_url("http://127.0.0.1:1234/en/channels/explore/")
            .expect("loopback web player")
            .with_expected_key_fingerprint(&"ab".repeat(32))
            .expect("loopback fingerprint");
        assert_eq!(config.expected_key_fingerprint(), "ab".repeat(32));
    }

    #[test]
    fn runtime_key_settings_are_pinned_in_production() {
        let config = DeezerConfig::default();
        assert_eq!(
            config
                .clone()
                .with_expected_key_fingerprint(&"ab".repeat(32)),
            Err(ConfigError::TestOnlyOverride {
                option: "expected key fingerprint"
            })
        );
        assert_eq!(
            config.with_web_player_url("https://evil.test/explore/"),
            Err(ConfigError::UnsupportedHost {
                endpoint: "web_player"
            })
        );
        let loopback = DeezerConfig::new(
            "http://127.0.0.1:1/ajax/gw-light.php",
            "http://127.0.0.1:1",
            "http://127.0.0.1:1/v1/get_url",
        )
        .expect("loopback");
        assert_eq!(
            loopback.with_expected_key_fingerprint("not-a-fingerprint"),
            Err(ConfigError::InvalidFingerprint)
        );
    }

    #[test]
    fn asset_urls_allow_only_https_deezer_cdn_hosts_in_production() {
        let config = DeezerConfig::default();
        for allowed in [
            "https://www.deezer.com/en/channels/explore/",
            "https://cdn-files.dzcdn.net/app-web.js",
            "https://cdnt-stream.dzcdn.net/media/file?token=abc",
        ] {
            let url = Url::parse(allowed).expect("url");
            assert!(config.asset_url_allowed(&url), "allowed {allowed}");
        }
        for rejected in [
            "http://cdn-files.dzcdn.net/app-web.js",
            "https://evil.test/app-web.js",
            "https://deezer.com.evil.test/app-web.js",
            "https://user@cdn-files.dzcdn.net/app-web.js",
            "https://cdn-files.dzcdn.net:8443/app-web.js",
            "https://cdn-files.dzcdn.net/app-web.js#fragment",
        ] {
            let url = Url::parse(rejected).expect("url");
            assert!(!config.asset_url_allowed(&url), "rejected {rejected}");
        }
    }

    #[test]
    fn remote_custom_hosts_and_unsafe_parts_are_rejected() {
        assert_eq!(
            DeezerConfig::new(
                "https://evil.test/ajax/gw-light.php",
                DEFAULT_PUBLIC_API_URL,
                DEFAULT_MEDIA_URL
            ),
            Err(ConfigError::UnsupportedHost {
                endpoint: "gateway"
            })
        );
        assert_eq!(
            DeezerConfig::new(
                "http://www.deezer.com/ajax/gw-light.php",
                DEFAULT_PUBLIC_API_URL,
                DEFAULT_MEDIA_URL
            ),
            Err(ConfigError::UnsupportedHost {
                endpoint: "gateway"
            })
        );
        assert_eq!(
            DeezerConfig::new(
                "https://www.deezer.com/ajax/gw-light.php?api_token=leak",
                DEFAULT_PUBLIC_API_URL,
                DEFAULT_MEDIA_URL
            ),
            Err(ConfigError::UnsafeUrlParts {
                endpoint: "gateway"
            })
        );
        assert_eq!(
            DeezerConfig::new("not a url", DEFAULT_PUBLIC_API_URL, DEFAULT_MEDIA_URL),
            Err(ConfigError::InvalidUrl {
                endpoint: "gateway"
            })
        );
    }
}
