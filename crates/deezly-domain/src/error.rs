//! Normalised provider error set (ADR 0006).

use std::error::Error;
use std::time::Duration;

/// Closed set of provider error kinds, used for matching and localisation keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderErrorKind {
    /// Timeout, DNS, TLS, connection reset, or offline.
    Network,
    /// Missing, invalid, expired, or revoked session.
    AuthExpired,
    /// Quota or rate limit reached.
    RateLimited,
    /// Not found or temporarily unavailable.
    Unavailable,
    /// Capability or operation not supported by this provider.
    Unsupported,
    /// Malformed or undecodable response or stream.
    InvalidContent,
}

/// Normalised provider error with its original cause preserved.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Network or transport failure.
    #[error("network error: {0}")]
    Network(#[source] Box<dyn Error + Send + Sync>),
    /// Missing, invalid, expired, or revoked session.
    #[error("authentication expired or invalid: {0}")]
    AuthExpired(#[source] Box<dyn Error + Send + Sync>),
    /// Rate limit or quota reached, with an optional delay from the provider.
    #[error("rate limited: {source}")]
    RateLimited {
        /// Plain description for the error chain; never contains a secret.
        #[source]
        source: Box<dyn Error + Send + Sync>,
        /// Delay requested by the provider, if any.
        retry_after: Option<Duration>,
    },
    /// Not found or temporarily unavailable.
    #[error("unavailable: {0}")]
    Unavailable(#[source] Box<dyn Error + Send + Sync>),
    /// Capability or operation not supported by this provider.
    #[error("unsupported by provider")]
    Unsupported,
    /// Malformed or undecodable response or stream.
    #[error("invalid content: {0}")]
    InvalidContent(#[source] Box<dyn Error + Send + Sync>),
}

impl ProviderError {
    /// Creates a network error from its cause.
    pub fn network(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Network(Box::new(source))
    }

    /// Creates an authentication error from its cause.
    pub fn auth_expired(source: impl Error + Send + Sync + 'static) -> Self {
        Self::AuthExpired(Box::new(source))
    }

    /// Creates a rate-limited error with an optional provider delay.
    pub fn rate_limited(
        source: impl Error + Send + Sync + 'static,
        retry_after: Option<Duration>,
    ) -> Self {
        Self::RateLimited {
            source: Box::new(source),
            retry_after,
        }
    }

    /// Creates an unavailable error from its cause.
    pub fn unavailable(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Unavailable(Box::new(source))
    }

    /// Creates the unsupported error.
    #[must_use]
    pub const fn unsupported() -> Self {
        Self::Unsupported
    }

    /// Creates an invalid-content error from its cause.
    pub fn invalid_content(source: impl Error + Send + Sync + 'static) -> Self {
        Self::InvalidContent(Box::new(source))
    }

    /// Creates the cancellation error used when an operation is abandoned.
    ///
    /// The closed error set has no cancellation variant (ADR 0006), so a
    /// cancelled operation reports `Unavailable` with a cancellation cause.
    /// Callers normally drop the future instead of reading the result.
    pub fn cancelled() -> Self {
        Self::unavailable(std::io::Error::other("operation cancelled"))
    }

    /// Returns the closed error kind.
    #[must_use]
    pub const fn kind(&self) -> ProviderErrorKind {
        match self {
            Self::Network(_) => ProviderErrorKind::Network,
            Self::AuthExpired(_) => ProviderErrorKind::AuthExpired,
            Self::RateLimited { .. } => ProviderErrorKind::RateLimited,
            Self::Unavailable(_) => ProviderErrorKind::Unavailable,
            Self::Unsupported => ProviderErrorKind::Unsupported,
            Self::InvalidContent(_) => ProviderErrorKind::InvalidContent,
        }
    }

    /// Returns the provider-requested retry delay for rate limits.
    #[must_use]
    pub const fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cause() -> std::io::Error {
        std::io::Error::other("synthetic cause")
    }

    #[test]
    fn every_variant_reports_its_kind_and_keeps_its_cause() {
        let cases = [
            (ProviderError::network(cause()), ProviderErrorKind::Network),
            (
                ProviderError::auth_expired(cause()),
                ProviderErrorKind::AuthExpired,
            ),
            (
                ProviderError::rate_limited(cause(), Some(Duration::from_secs(30))),
                ProviderErrorKind::RateLimited,
            ),
            (
                ProviderError::unavailable(cause()),
                ProviderErrorKind::Unavailable,
            ),
            (
                ProviderError::invalid_content(cause()),
                ProviderErrorKind::InvalidContent,
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.kind(), expected);
            let source = std::error::Error::source(&error).unwrap();
            assert!(source.to_string().contains("synthetic cause"));
        }

        let unsupported = ProviderError::unsupported();
        assert_eq!(unsupported.kind(), ProviderErrorKind::Unsupported);
        assert!(std::error::Error::source(&unsupported).is_none());
    }

    #[test]
    fn retry_after_is_exposed_for_rate_limits_only() {
        let limited = ProviderError::rate_limited(cause(), Some(Duration::from_secs(12)));
        assert_eq!(limited.retry_after(), Some(Duration::from_secs(12)));
        let limited_without = ProviderError::rate_limited(cause(), None);
        assert_eq!(limited_without.retry_after(), None);
        assert_eq!(ProviderError::network(cause()).retry_after(), None);
    }

    #[test]
    fn cancelled_operation_maps_to_unavailable() {
        let error = ProviderError::cancelled();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        assert!(error.to_string().contains("cancelled"));
    }
}
