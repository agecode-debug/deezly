//! Domain entities and provider-agnostic value types.

use serde::{Deserialize, Serialize};

use crate::ids::{AlbumId, ArtistId, PlaylistId, TrackId};

/// Artist metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    /// Artist identifier.
    pub id: ArtistId,
    /// Display name.
    pub name: String,
}

/// Album metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    /// Album identifier.
    pub id: AlbumId,
    /// Album title.
    pub title: String,
    /// Main artist display name.
    pub artist: String,
    /// Release year when known.
    pub year: Option<u16>,
    /// Number of tracks when known.
    pub track_count: Option<u32>,
}

/// Track metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Track identifier.
    pub id: TrackId,
    /// Track title.
    pub title: String,
    /// Main artist display name.
    pub artist: String,
    /// Album title when known.
    pub album: Option<String>,
    /// Duration in milliseconds when known.
    pub duration_ms: Option<u64>,
}

/// Playlist metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    /// Playlist identifier.
    pub id: PlaylistId,
    /// Playlist title.
    pub title: String,
    /// Optional description.
    pub description: Option<String>,
    /// Number of tracks when known.
    pub track_count: Option<u32>,
}

/// One search result item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "item", rename_all = "snake_case")]
pub enum SearchItem {
    /// A track result.
    Track(Track),
    /// An album result.
    Album(Album),
    /// An artist result.
    Artist(Artist),
    /// A playlist result.
    Playlist(Playlist),
}

impl SearchItem {
    /// Returns a stable de-duplication key that includes the entity kind.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Track(track) => format!("track:{}", track.id.as_str()),
            Self::Album(album) => format!("album:{}", album.id.as_str()),
            Self::Artist(artist) => format!("artist:{}", artist.id.as_str()),
            Self::Playlist(playlist) => format!("playlist:{}", playlist.id.as_str()),
        }
    }
}

/// Quality tier declared by a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioQuality {
    /// Stable quality identifier passed back to `resolve_audio`.
    pub id: String,
    /// Localisation key for the user-facing label (REQ-705).
    pub label_key: String,
    /// Codec description for diagnostics (for example `mp3`, `flac`).
    pub codec: String,
    /// Whether the quality is lossless.
    pub lossless: bool,
    /// Maximum sample rate in hertz when known.
    pub max_sample_rate_hz: Option<u32>,
    /// Maximum bit depth when known.
    pub max_bit_depth: Option<u8>,
}

/// Request rate budget declared by a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateBudget {
    /// Sustained requests per second.
    pub sustained_per_second: u32,
    /// Maximum burst size.
    pub burst: u32,
}

/// Authentication mechanism declared by a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    /// No authentication.
    None,
    /// Session cookie entered by the listener (Deezer ARL in v1).
    SessionCookie,
    /// Documented user name and password flow.
    Password,
    /// Documented documented OAuth authorisation-code flow with PKCE.
    OAuthPkce,
}

/// Signed-in account profile exposed by a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Provider-scoped account identifier.
    pub id: String,
    /// Display name shown in the interface.
    pub display_name: String,
}

/// Repeat mode of the playback queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    /// Stop at the end of the queue.
    #[default]
    Off,
    /// Wrap to the first item after the last one.
    All,
    /// Repeat the current item.
    One,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_item_keys_include_the_entity_kind() {
        let track = SearchItem::Track(Track {
            id: TrackId::new("1"),
            title: "Title".to_owned(),
            artist: "Artist".to_owned(),
            album: None,
            duration_ms: None,
        });
        let album = SearchItem::Album(Album {
            id: AlbumId::new("1"),
            title: "Title".to_owned(),
            artist: "Artist".to_owned(),
            year: None,
            track_count: None,
        });
        assert_eq!(track.key(), "track:1");
        assert_eq!(album.key(), "album:1");
        assert_ne!(track.key(), album.key());
    }

    #[test]
    fn repeat_mode_defaults_to_off_and_round_trips() {
        assert_eq!(RepeatMode::default(), RepeatMode::Off);
        let json = serde_json::to_string(&RepeatMode::One).unwrap();
        assert_eq!(json, "\"one\"");
        let back: RepeatMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, RepeatMode::One);
    }
}
