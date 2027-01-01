//! Sanitised internal errors for the Deezer provider.
//!
//! Error values never contain request URLs, query strings, cookies, tokens,
//! response bodies, or raw server messages (ADR 0010, REQ-208, REQ-602).

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal error type in a private module; pub would trip unreachable_pub"
)]

use std::time::Duration;

use deezly_domain::error::ProviderError;

/// Internal error with sanitised details; mapped to the closed provider error
/// set at the trait boundary.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DeezerError {
    /// Transport failure category without the request URL.
    #[error("transport failure: {kind}")]
    Transport {
        /// Stable category such as `timeout` or `connect`.
        kind: &'static str,
    },
    /// Non-success HTTP status.
    #[error("HTTP status {status}")]
    HttpStatus {
        /// Numeric HTTP status code.
        status: u16,
    },
    /// Remote error envelope with a sanitised code and fixed kind label.
    #[error("remote error code {code} kind {kind}")]
    Remote {
        /// Short sanitised error code.
        code: String,
        /// Fixed error kind label.
        kind: &'static str,
    },
    /// The response exceeded the configured size bound.
    #[error("response exceeds the size limit")]
    TooLarge,
    /// The response was not valid JSON.
    #[error("malformed JSON response")]
    InvalidJson,
    /// The JSON document did not match the expected response shape.
    #[error("unexpected response shape: {field}")]
    Shape {
        /// Expected field or shape label.
        field: &'static str,
    },
    /// An identifier was not a positive decimal number.
    #[error("invalid identifier for {entity}")]
    InvalidIdentifier {
        /// Entity kind whose identifier was rejected.
        entity: &'static str,
    },
    /// A pagination cursor was malformed or belonged to another provider.
    #[error("invalid or foreign pagination cursor")]
    InvalidCursor,
    /// No stored Deezer credential exists.
    #[error("missing Deezer session credential")]
    MissingCredential,
    /// The session credential was missing or malformed.
    #[error("missing or malformed Deezer session credential")]
    InvalidCredential,
    /// The stored session opened anonymously or expired.
    #[error("Deezer session is anonymous or expired")]
    AnonymousSession,
    /// The account has no loved-tracks playlist identifier.
    #[error("Deezer account favourites list is unavailable")]
    FavouritesUnavailable,
    /// Runtime key retrieval, extraction, fingerprint or manual key failed.
    #[error("Deezer runtime key is unavailable")]
    KeyUnavailable,
    /// The authenticated session carries no media licence token.
    #[error("Deezer media licence is unavailable")]
    LicenseUnavailable,
    /// The requested quality is not included in the account entitlement.
    #[error("requested audio quality is not entitled")]
    QualityNotEntitled,
    /// A manual session key was not exactly 16 bytes.
    #[error("manual session key must be 16 bytes")]
    InvalidSessionKey,
    /// The media endpoint refused or downgraded the licence request.
    #[error("media licence refused: code {code} kind {kind}")]
    MediaRefused {
        /// Short sanitised error code.
        code: String,
        /// Fixed error kind label.
        kind: &'static str,
    },
    /// The audio stream was truncated, miscut, or could not be decrypted.
    #[error("audio stream corrupt: {detail}")]
    StreamCorrupt {
        /// Sanitised corruption label.
        detail: &'static str,
    },
    /// The provider returned a malformed successful response.
    #[error("provider response mismatch: {detail}")]
    ResponseMismatch {
        /// Sanitised mismatch label.
        detail: &'static str,
    },
}

impl DeezerError {
    /// Returns the stable category label of a `reqwest` error without keeping
    /// its URL-bearing value.
    pub(crate) fn transport_kind(error: &reqwest::Error) -> &'static str {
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

    /// Classifies a `reqwest` error without keeping its URL-bearing value.
    pub(crate) fn transport(error: &reqwest::Error) -> Self {
        Self::Transport {
            kind: Self::transport_kind(error),
        }
    }

    /// Wraps this error as a network error.
    pub(crate) fn into_network(self) -> ProviderError {
        ProviderError::network(self)
    }

    /// Wraps this error as an authentication error.
    pub(crate) fn into_auth(self) -> ProviderError {
        ProviderError::auth_expired(self)
    }

    /// Wraps this error as an unavailable error.
    pub(crate) fn into_unavailable(self) -> ProviderError {
        ProviderError::unavailable(self)
    }

    /// Wraps this error as an invalid-content error.
    pub(crate) fn into_invalid(self) -> ProviderError {
        ProviderError::invalid_content(self)
    }

    /// Wraps this error as a rate-limit error.
    pub(crate) fn into_rate_limited(self, retry_after: Option<Duration>) -> ProviderError {
        ProviderError::rate_limited(self, retry_after)
    }
}
