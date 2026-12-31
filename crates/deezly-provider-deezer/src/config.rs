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
/// Verified Deezer media licence endpoint; not called in this increment.
pub(crate) const DEFAULT_MEDIA_URL: &str = "https://media.deezer.com/v1/get_url";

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
}

/// Deezer provider endpoints and timeouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeezerConfig {
    pub(crate) gateway_url: String,
    pub(crate) public_api_url: String,
    pub(crate) media_url: String,
    pub(crate) connect_timeout: Duration,
    pub(crate) request_timeout: Duration,
}

impl Default for DeezerConfig {
    fn default() -> Self {
        Self {
            gateway_url: DEFAULT_GATEWAY_URL.to_owned(),
            public_api_url: DEFAULT_PUBLIC_API_URL.to_owned(),
            media_url: DEFAULT_MEDIA_URL.to_owned(),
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
            connect_timeout: default.connect_timeout,
            request_timeout: default.request_timeout,
        })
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

    /// Parses the configured media endpoint (origin allowlist and M3 increment 5).
    pub(crate) fn media_url(&self) -> Result<Url, ConfigError> {
        parse_endpoint(&self.media_url, "media")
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

fn is_loopback(url: &Url) -> bool {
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
        assert_eq!(config.connect_timeout, Duration::from_secs(5));
        assert_eq!(config.request_timeout, Duration::from_secs(20));
        assert_eq!(
            config.gateway_url().expect("default gateway").as_str(),
            DEFAULT_GATEWAY_URL
        );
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
