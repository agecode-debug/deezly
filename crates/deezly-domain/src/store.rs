//! Local persistence ports implemented by `deezly-store` (ADR 0002, ADR 0009).

use std::error::Error;

use async_trait::async_trait;

use crate::ids::{PlaylistId, TrackId};
use crate::model::{Playlist, Track};
use crate::playlist::PlaylistRuleError;
use crate::snapshot::{QueueSnapshot, SnapshotError};

/// Closed error set at the local store boundary.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The backend (SQLite or file system) reported an error.
    #[error("store backend error: {0}")]
    Backend(#[source] Box<dyn Error + Send + Sync>),
    /// A playlist rule rejected the operation.
    #[error("playlist rule error: {0}")]
    Rule(#[from] PlaylistRuleError),
    /// A queue snapshot document is invalid.
    #[error("invalid queue snapshot: {0}")]
    Snapshot(#[from] SnapshotError),
    /// The store file has a schema version newer than this build supports.
    #[error("store schema version {found} is newer than supported version {supported}")]
    NewerSchema {
        /// Version found in the store file.
        found: u32,
        /// Version supported by this build.
        supported: u32,
    },
    /// The store file is corrupt and could not be recovered.
    #[error("store is corrupt: {0}")]
    Corrupt(String),
    /// Stored data cannot be decoded or violates a rule.
    #[error("invalid stored data: {0}")]
    InvalidData(String),
    /// The requested entity does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The store worker thread is no longer running.
    #[error("store worker is not running")]
    Closed,
    /// The platform data directory could not be resolved or prepared.
    #[error("store environment error: {0}")]
    Environment(String),
}

impl StoreError {
    /// Wraps a backend error as a store error.
    pub fn backend(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Backend(Box::new(source))
    }
}

/// Local playlists stored on the device (REQ-403).
#[async_trait]
pub trait LocalPlaylistStore: Send + Sync {
    /// Lists local playlists with their track counts.
    async fn list_playlists(&self) -> Result<Vec<Playlist>, StoreError>;

    /// Creates a local playlist with a validated title.
    async fn create_playlist(&self, title: &str) -> Result<Playlist, StoreError>;

    /// Renames a local playlist.
    async fn rename_playlist(&self, id: &PlaylistId, title: &str) -> Result<Playlist, StoreError>;

    /// Deletes a local playlist and its track entries.
    async fn delete_playlist(&self, id: &PlaylistId) -> Result<(), StoreError>;

    /// Lists track identifiers of a local playlist in order.
    async fn playlist_track_ids(&self, id: &PlaylistId) -> Result<Vec<TrackId>, StoreError>;

    /// Appends a track to a local playlist; duplicates are rejected.
    async fn add_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), StoreError>;

    /// Removes a track from a local playlist.
    async fn remove_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), StoreError>;

    /// Moves a track to a new zero-based position in a local playlist.
    async fn reorder_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
        new_index: usize,
    ) -> Result<(), StoreError>;
}

/// Queue snapshot persistence (REQ-405, ADR 0009).
#[async_trait]
pub trait QueueSnapshotStore: Send + Sync {
    /// Loads the saved queue snapshot.
    ///
    /// An unreadable JSON document is discarded alone (the row is deleted) and
    /// the call returns `Ok(None)`; the rest of the store is kept.
    async fn load_queue_snapshot(&self) -> Result<Option<QueueSnapshot>, StoreError>;

    /// Saves or replaces the queue snapshot.
    async fn save_queue_snapshot(&self, snapshot: &QueueSnapshot) -> Result<(), StoreError>;

    /// Deletes the saved queue snapshot.
    async fn clear_queue_snapshot(&self) -> Result<(), StoreError>;
}

/// A local library folder registered for indexing (ADR 0009, M3-R4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFolder {
    /// Opaque folder identifier derived from the canonical folder path.
    pub id: String,
    /// Security-scoped bookmark blob; empty until M4 (decision M3-R4).
    pub bookmark: Vec<u8>,
    /// Folder path shown to the listener.
    pub display_path: String,
    /// Registration time in Unix seconds.
    pub added_at: i64,
}

/// A track indexed from a local library folder (ADR 0009).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedTrack {
    /// Deterministic opaque track identifier.
    pub id: TrackId,
    /// Identifier of the folder that owns the file.
    pub folder_id: String,
    /// Path of the file relative to its folder root.
    pub relative_path: String,
    /// Track title (tag or file-name fallback).
    pub title: String,
    /// Track artist (tag or fallback).
    pub artist: String,
    /// Album title when known.
    pub album: Option<String>,
    /// Track number within its disc when known.
    pub track_number: Option<u32>,
    /// Disc number when known.
    pub disc_number: Option<u32>,
    /// Release year when known.
    pub year: Option<u16>,
    /// Genre when known.
    pub genre: Option<String>,
    /// Duration in milliseconds when known.
    pub duration_ms: Option<u64>,
    /// Source codec name (for example `flac`, `mp3`, `aac`, `alac`, `vorbis`, `wav`).
    pub codec: String,
    /// Sample rate in hertz when known.
    pub sample_rate_hz: Option<u32>,
    /// Bit depth when known.
    pub bit_depth: Option<u8>,
    /// Channel count when known.
    pub channels: Option<u8>,
    /// File size in bytes.
    pub file_size: u64,
    /// Last modification time in Unix seconds.
    pub modified_at: i64,
}

impl IndexedTrack {
    /// Builds the provider-agnostic track metadata for this indexed file.
    #[must_use]
    pub fn to_track(&self) -> Track {
        Track {
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            duration_ms: self.duration_ms,
        }
    }
}

/// Local library index persistence (REQ-204, ADR 0009).
#[async_trait]
pub trait LibraryIndex: Send + Sync {
    /// Lists registered library folders ordered by registration.
    async fn list_folders(&self) -> Result<Vec<LibraryFolder>, StoreError>;

    /// Inserts or updates a library folder, keeping the original registration time.
    async fn upsert_folder(&self, folder: &LibraryFolder) -> Result<(), StoreError>;

    /// Removes a library folder and its indexed tracks.
    async fn remove_folder(&self, folder_id: &str) -> Result<(), StoreError>;

    /// Replaces all indexed tracks of a folder in one transaction.
    async fn replace_folder_tracks(
        &self,
        folder_id: &str,
        tracks: &[IndexedTrack],
    ) -> Result<(), StoreError>;

    /// Lists all indexed tracks in deterministic order.
    async fn list_tracks(&self) -> Result<Vec<IndexedTrack>, StoreError>;
}

/// Local favourites persisted on the device (REQ-404).
#[async_trait]
pub trait LocalFavouritesStore: Send + Sync {
    /// Lists favourite local track identifiers in insertion order.
    async fn list_local_favourites(&self) -> Result<Vec<TrackId>, StoreError>;

    /// Adds or removes a local favourite; adding twice keeps the first entry.
    async fn set_local_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
    ) -> Result<(), StoreError>;

    /// Reports whether a local track is a favourite.
    async fn is_local_favourite(&self, track_id: &TrackId) -> Result<bool, StoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_track_exposes_provider_track_metadata() {
        let indexed = IndexedTrack {
            id: TrackId::new("local-track-1"),
            folder_id: "local-folder-1".to_owned(),
            relative_path: "sub/track.flac".to_owned(),
            title: "Track".to_owned(),
            artist: "Artist".to_owned(),
            album: Some("Album".to_owned()),
            track_number: Some(2),
            disc_number: Some(1),
            year: Some(2024),
            genre: Some("Electronic".to_owned()),
            duration_ms: Some(1_500),
            codec: "flac".to_owned(),
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            file_size: 4_096,
            modified_at: 1_700_000_000,
        };
        let track = indexed.to_track();
        assert_eq!(track.id, indexed.id);
        assert_eq!(track.title, "Track");
        assert_eq!(track.artist, "Artist");
        assert_eq!(track.album.as_deref(), Some("Album"));
        assert_eq!(track.duration_ms, Some(1_500));
    }
}
