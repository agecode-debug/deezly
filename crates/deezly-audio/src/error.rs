//! Typed audio errors mapped onto the normalised provider error set (ADR 0005, ADR 0006).

use deezly_domain::error::{ProviderError, ProviderErrorKind};
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};

/// Typed audio pipeline error, mapped onto the normalised error kinds of ADR 0006.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
    /// The container, codec, or a stream feature is not supported.
    #[error("unsupported audio: {detail}")]
    Unsupported {
        /// Plain description of the unsupported feature.
        detail: String,
    },
    /// The stream data is malformed, corrupt, truncated, or inconsistent.
    #[error("invalid audio content: {detail}")]
    InvalidContent {
        /// Plain description of the content problem.
        detail: String,
    },
    /// No output device or no supported output configuration is available.
    #[error("audio unavailable: {detail}")]
    Unavailable {
        /// Plain description of the availability problem.
        detail: String,
    },
    /// A provider audio source read failed.
    #[error("audio source error: {detail}")]
    Source {
        /// Normalised kind of the underlying provider error.
        kind: ProviderErrorKind,
        /// Plain description of the source failure; never contains secrets.
        detail: String,
    },
}

impl AudioError {
    /// Creates an unsupported-audio error.
    pub fn unsupported(detail: impl Into<String>) -> Self {
        Self::Unsupported {
            detail: detail.into(),
        }
    }

    /// Creates an invalid-content error.
    pub fn invalid_content(detail: impl Into<String>) -> Self {
        Self::InvalidContent {
            detail: detail.into(),
        }
    }

    /// Creates an unavailable-audio error.
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self::Unavailable {
            detail: detail.into(),
        }
    }

    /// Creates a source error from a normalised kind and detail.
    pub fn source_error_kind(kind: ProviderErrorKind, detail: impl Into<String>) -> Self {
        Self::Source {
            kind,
            detail: detail.into(),
        }
    }

    /// Converts a provider error into a source error, keeping its normalised kind.
    #[must_use]
    pub fn from_provider_error(error: &ProviderError) -> Self {
        Self::Source {
            kind: error.kind(),
            detail: error.to_string(),
        }
    }

    /// Returns the normalised error kind of the provider error set (ADR 0006).
    #[must_use]
    pub const fn kind(&self) -> ProviderErrorKind {
        match self {
            Self::Unsupported { .. } => ProviderErrorKind::Unsupported,
            Self::InvalidContent { .. } => ProviderErrorKind::InvalidContent,
            Self::Unavailable { .. } => ProviderErrorKind::Unavailable,
            Self::Source { kind, .. } => *kind,
        }
    }

    /// Converts this error into the normalised provider error, preserving it as the cause.
    #[must_use]
    pub fn into_provider_error(self) -> ProviderError {
        match self.kind() {
            ProviderErrorKind::Unsupported => ProviderError::Unsupported,
            ProviderErrorKind::InvalidContent => ProviderError::invalid_content(self),
            ProviderErrorKind::Network => ProviderError::network(self),
            ProviderErrorKind::AuthExpired => ProviderError::auth_expired(self),
            ProviderErrorKind::RateLimited => ProviderError::rate_limited(self, None),
            ProviderErrorKind::Unavailable => ProviderError::unavailable(self),
        }
    }
}

/// Wraps a typed audio error in an `io::Error` so Symphonia can carry it unchanged.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn io_error(error: AudioError) -> std::io::Error {
    std::io::Error::other(error)
}

/// Recovers a typed audio error previously wrapped by [`io_error`].
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn typed_from_io(error: &std::io::Error) -> Option<AudioError> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<AudioError>())
        .cloned()
}

/// Maps a Symphonia error to the typed audio error set, preserving source failures.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn map_symphonia_error(context: &str, error: SymphoniaError) -> AudioError {
    match error {
        SymphoniaError::IoError(io) => {
            if let Some(typed) = typed_from_io(&io) {
                return typed;
            }
            let detail = format!("{context}: {io}");
            match io.kind() {
                std::io::ErrorKind::TimedOut
                | std::io::ErrorKind::WouldBlock
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::NotConnected
                | std::io::ErrorKind::BrokenPipe => {
                    AudioError::source_error_kind(ProviderErrorKind::Network, detail)
                }
                _ => AudioError::invalid_content(detail),
            }
        }
        SymphoniaError::Unsupported(feature) => {
            AudioError::unsupported(format!("{context}: {feature}"))
        }
        SymphoniaError::DecodeError(message) => {
            AudioError::invalid_content(format!("{context}: {message}"))
        }
        SymphoniaError::SeekError(kind) => match kind {
            SeekErrorKind::Unseekable => {
                AudioError::unsupported(format!("{context}: stream is not seekable"))
            }
            SeekErrorKind::ForwardOnly => {
                AudioError::unsupported(format!("{context}: stream can only be seeked forward"))
            }
            SeekErrorKind::OutOfRange => AudioError::invalid_content(format!(
                "{context}: requested seek timestamp is out-of-range"
            )),
            SeekErrorKind::InvalidTrack => {
                AudioError::invalid_content(format!("{context}: invalid track id"))
            }
            _ => AudioError::invalid_content(format!("{context}: seek failed")),
        },
        SymphoniaError::LimitError(constraint) => {
            AudioError::invalid_content(format!("{context}: limit reached: {constraint}"))
        }
        SymphoniaError::ResetRequired => {
            AudioError::invalid_content(format!("{context}: decoder reset required"))
        }
        other => AudioError::invalid_content(format!("{context}: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_maps_to_a_normalised_kind_and_provider_error() {
        let cases = [
            (
                AudioError::unsupported("codec"),
                ProviderErrorKind::Unsupported,
            ),
            (
                AudioError::invalid_content("corrupt"),
                ProviderErrorKind::InvalidContent,
            ),
            (
                AudioError::unavailable("no device"),
                ProviderErrorKind::Unavailable,
            ),
            (
                AudioError::source_error_kind(ProviderErrorKind::Network, "reset"),
                ProviderErrorKind::Network,
            ),
            (
                AudioError::source_error_kind(ProviderErrorKind::Unavailable, "cancelled"),
                ProviderErrorKind::Unavailable,
            ),
            (
                AudioError::source_error_kind(ProviderErrorKind::InvalidContent, "short read"),
                ProviderErrorKind::InvalidContent,
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.kind(), expected);
            let provider = error.into_provider_error();
            assert_eq!(provider.kind(), expected);
            if expected != ProviderErrorKind::Unsupported {
                let source = std::error::Error::source(&provider).expect("cause is preserved");
                assert!(source.to_string().contains("audio"));
            }
        }
    }

    #[test]
    fn provider_errors_keep_their_kind_and_detail() {
        let provider = ProviderError::network(std::io::Error::other("connection reset"));
        let audio = AudioError::from_provider_error(&provider);
        assert_eq!(audio.kind(), ProviderErrorKind::Network);
        assert!(audio.to_string().contains("connection reset"));

        let cancelled = ProviderError::cancelled();
        let audio = AudioError::from_provider_error(&cancelled);
        assert_eq!(audio.kind(), ProviderErrorKind::Unavailable);
    }

    #[test]
    fn symphonia_errors_map_to_typed_kinds() {
        let unsupported = map_symphonia_error("probe", SymphoniaError::Unsupported("no format"));
        assert_eq!(unsupported.kind(), ProviderErrorKind::Unsupported);

        let corrupt = map_symphonia_error("decode", SymphoniaError::DecodeError("bad frame"));
        assert_eq!(corrupt.kind(), ProviderErrorKind::InvalidContent);

        let unseekable =
            map_symphonia_error("seek", SymphoniaError::SeekError(SeekErrorKind::Unseekable));
        assert_eq!(unseekable.kind(), ProviderErrorKind::Unsupported);

        let out_of_range =
            map_symphonia_error("seek", SymphoniaError::SeekError(SeekErrorKind::OutOfRange));
        assert_eq!(out_of_range.kind(), ProviderErrorKind::InvalidContent);

        let timed_out = map_symphonia_error(
            "demux",
            SymphoniaError::IoError(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "read timed out",
            )),
        );
        assert_eq!(timed_out.kind(), ProviderErrorKind::Network);

        let truncated = map_symphonia_error(
            "demux",
            SymphoniaError::IoError(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
        );
        assert_eq!(truncated.kind(), ProviderErrorKind::InvalidContent);
    }

    #[test]
    fn typed_io_errors_round_trip_through_symphonia() {
        let original = AudioError::source_error_kind(ProviderErrorKind::Network, "stream reset");
        let wrapped =
            map_symphonia_error("read", SymphoniaError::IoError(io_error(original.clone())));
        assert_eq!(wrapped, original);
    }
}
