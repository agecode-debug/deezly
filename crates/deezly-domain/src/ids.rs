//! Stable newtype identifiers used across the domain and providers.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates an identifier from any string-like value.
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// Returns the identifier as a string slice.
            pub const fn as_str(&self) -> &str {
                self.0.as_str()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.0.as_str())
            }
        }
    };
}

define_id!(
    /// Stable identifier of a provider (for example `fake`, `local`, `deezer`).
    ProviderId
);
define_id!(
    /// Identifier of an artist inside a provider.
    ArtistId
);
define_id!(
    /// Identifier of an album inside a provider.
    AlbumId
);
define_id!(
    /// Identifier of a track inside a provider.
    TrackId
);
define_id!(
    /// Identifier of a playlist inside a provider or in the local store.
    PlaylistId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_exposes_text_and_display() {
        let id = TrackId::new("track-1");
        assert_eq!(id.as_str(), "track-1");
        assert_eq!(id.to_string(), "track-1");
        assert_eq!(id, TrackId::new("track-1".to_owned()));
    }

    #[test]
    fn id_serialises_as_a_string() {
        let id = PlaylistId::new("playlist-7");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"playlist-7\"");
        let back: PlaylistId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }
}
