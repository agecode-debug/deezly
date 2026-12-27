//! Local persistence ports implemented by `deezly-store` (ADR 0002, ADR 0009).

use std::error::Error;

use async_trait::async_trait;

use crate::ids::{PlaylistId, TrackId};
use crate::model::Playlist;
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
