//! Local persistence ports implemented by `deezly-store` (ADR 0002, ADR 0009).

use std::error::Error;
use std::time::Duration;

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

/// Listener settings stored as key/value text (ADR 0009, M4-R2).
#[async_trait]
pub trait SettingsStore: Send + Sync {
    /// Reads a setting value, or `None` when the key is absent.
    async fn get_setting(&self, key: &str) -> Result<Option<String>, StoreError>;

    /// Inserts or overwrites a setting value in one transaction.
    async fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError>;

    /// Removes a setting, returning whether the key existed.
    async fn remove_setting(&self, key: &str) -> Result<bool, StoreError>;
}

/// Public catalogue entity kinds allowed in the metadata cache (ADR 0008, M4-R2).
///
/// Search result pages and account-scoped entities are deliberately absent:
/// the store rejects any other kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CacheEntityKind {
    /// Artist metadata.
    Artist,
    /// Album metadata.
    Album,
    /// Track metadata.
    Track,
    /// Public playlist metadata (never the listener's own playlists).
    PublicPlaylist,
}

impl CacheEntityKind {
    /// Stable storage key written to `metadata_cache.entity_kind`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Track => "track",
            Self::PublicPlaylist => "public_playlist",
        }
    }
}

/// Freshness of a cached metadata entry relative to a [`CachePolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheFreshness {
    /// Younger than the metadata TTL and usable without a refresh.
    Fresh,
    /// Past the TTL but still inside the stale display window.
    Stale,
    /// Past the stale window; the entry must be deleted and re-fetched.
    Expired,
}

/// Metadata cache time and size policy (ADR 0008, M4-R2).
///
/// The SQLite store applies [`CachePolicy::standard`]. Callers classifying
/// entries read from the store with [`CachedMetadata::freshness`] should use
/// the same policy values (normally `CachePolicy::standard()` or `Default`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePolicy {
    /// Entries younger than this are served without a refresh (24 h).
    pub metadata_ttl: Duration,
    /// Entries may be shown stale on fetch failure up to this age (7 days).
    pub stale_window: Duration,
    /// Largest JSON payload accepted in the cache (64 KiB).
    pub max_entry_bytes: usize,
    /// Global payload cap across providers (16 MiB).
    pub max_total_bytes: usize,
    /// Free-page threshold above which incremental vacuum runs (4 MiB).
    pub incremental_vacuum_threshold_bytes: u64,
}

impl CachePolicy {
    /// Standard policy values fixed by ADR 0008 and decision M4-R2.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            metadata_ttl: Duration::from_hours(24),
            stale_window: Duration::from_hours(7 * 24),
            max_entry_bytes: 64 * 1024,
            max_total_bytes: 16 * 1024 * 1024,
            incremental_vacuum_threshold_bytes: 4 * 1024 * 1024,
        }
    }

    /// Classifies an entry fetched at `fetched_at` relative to `now_unix_seconds`.
    ///
    /// Timestamps at or after `now_unix_seconds` (same second or clock skew)
    /// are fresh. An entry exactly at the TTL boundary is stale; an entry
    /// exactly at the end of the stale window is still stale and becomes
    /// expired one second later.
    #[must_use]
    pub fn freshness(&self, fetched_at: i64, now_unix_seconds: i64) -> CacheFreshness {
        let age = now_unix_seconds.saturating_sub(fetched_at);
        if age <= 0 {
            return CacheFreshness::Fresh;
        }
        let Ok(age) = u64::try_from(age) else {
            return CacheFreshness::Fresh;
        };
        if age < self.metadata_ttl.as_secs() {
            CacheFreshness::Fresh
        } else if age <= self.stale_window.as_secs() {
            CacheFreshness::Stale
        } else {
            CacheFreshness::Expired
        }
    }
}

impl Default for CachePolicy {
    fn default() -> Self {
        Self::standard()
    }
}

/// Metadata cache entry supplied by the caller before storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// Provider that owns the public catalogue entity.
    pub provider_id: String,
    /// Public catalogue entity kind.
    pub kind: CacheEntityKind,
    /// Provider entity identifier.
    pub entity_id: String,
    /// JSON object payload to store.
    pub payload_json: String,
    /// Fetch time in Unix seconds; the entry is written with `last_used_at` equal to it.
    pub fetched_at: i64,
}

/// Metadata cache entry read back from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedMetadata {
    /// Provider that owns the public catalogue entity.
    pub provider_id: String,
    /// Public catalogue entity kind.
    pub kind: CacheEntityKind,
    /// Provider entity identifier.
    pub entity_id: String,
    /// JSON object payload stored in the cache.
    pub payload_json: String,
    /// Payload length in bytes recorded when the entry was written.
    pub size_bytes: u64,
    /// Fetch time in Unix seconds.
    pub fetched_at: i64,
    /// Last read or write time in Unix seconds, used for LRU eviction.
    pub last_used_at: i64,
}

impl CachedMetadata {
    /// Classifies this entry relative to `policy` at `now_unix_seconds`.
    #[must_use]
    pub fn freshness(&self, policy: &CachePolicy, now_unix_seconds: i64) -> CacheFreshness {
        policy.freshness(self.fetched_at, now_unix_seconds)
    }
}

/// Metadata cache usage summary (ADR 0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheStats {
    /// Number of cached entries across all providers.
    pub entries: u64,
    /// Sum of recorded payload sizes across all entries.
    pub total_bytes: u64,
}

/// Result of an expired cleanup or cache purge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CachePurgeResult {
    /// Number of entries deleted by the operation.
    pub removed_entries: u64,
    /// Sum of payload sizes of the deleted entries.
    pub reclaimed_bytes: u64,
}

/// Bounded metadata cache port for public catalogue entities only (ADR 0008, M4-R2).
#[async_trait]
pub trait MetadataCache: Send + Sync {
    /// Reads an entry and touches its `last_used_at`.
    ///
    /// Entries past the stale window are deleted and reported as a miss.
    /// Entries inside the stale window are still returned so the caller can
    /// show them with a stale marker after a failed refresh. A corrupted row
    /// (invalid JSON, mismatched size or oversized payload) is deleted alone
    /// and reported as a miss.
    async fn get_metadata(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
        now_unix_seconds: i64,
    ) -> Result<Option<CachedMetadata>, StoreError>;

    /// Stores or replaces an entry and evicts least-recently-used entries
    /// (excluding the inserted entry) to keep total payload bytes at or below
    /// the global cap.
    ///
    /// Returns `Ok(false)` when the payload exceeds the entry size limit or
    /// the global cap, leaving the cache unchanged. Invalid keys or payloads
    /// return [`StoreError::InvalidData`].
    async fn put_metadata(&self, entry: &CacheEntry) -> Result<bool, StoreError>;

    /// Deletes one entry, returning whether a row was removed.
    async fn delete_metadata(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
    ) -> Result<bool, StoreError>;

    /// Deletes entries older than the stale window, reports removed entries
    /// and reclaimed payload bytes, and reclaims free pages with incremental
    /// vacuum when they exceed the configured threshold.
    ///
    /// The deletion is committed before vacuum maintenance; a vacuum failure
    /// is non-fatal and leaves the purge result valid.
    async fn cleanup_expired(&self, now_unix_seconds: i64) -> Result<CachePurgeResult, StoreError>;

    /// Returns entry count and total payload bytes across all providers.
    async fn cache_stats(&self) -> Result<CacheStats, StoreError>;

    /// Deletes every entry of one provider (sign-out cleanup, TM-20).
    async fn purge_provider_cache(&self, provider_id: &str)
    -> Result<CachePurgeResult, StoreError>;

    /// Deletes all cache entries, reports removed entries and reclaimed
    /// payload bytes, and runs full `VACUUM` (Preferences clear cache).
    ///
    /// The deletion is committed before `VACUUM`; a vacuum failure is
    /// non-fatal and leaves the purge result valid.
    async fn purge_all_cache(&self) -> Result<CachePurgeResult, StoreError>;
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

    #[test]
    fn cache_policy_uses_standard_limits_and_freshness_boundaries() {
        let policy = CachePolicy::default();
        assert_eq!(policy, CachePolicy::standard());
        assert_eq!(policy.metadata_ttl, Duration::from_hours(24));
        assert_eq!(policy.stale_window, Duration::from_hours(7 * 24));
        assert_eq!(policy.max_entry_bytes, 64 * 1024);
        assert_eq!(policy.max_total_bytes, 16 * 1024 * 1024);
        assert_eq!(policy.incremental_vacuum_threshold_bytes, 4 * 1024 * 1024);

        let fetched = 1_700_000_000_i64;
        assert_eq!(policy.freshness(fetched, fetched), CacheFreshness::Fresh);
        assert_eq!(
            policy.freshness(fetched, fetched + 1),
            CacheFreshness::Fresh
        );
        assert_eq!(
            policy.freshness(fetched, fetched + 24 * 60 * 60 - 1),
            CacheFreshness::Fresh
        );
        assert_eq!(
            policy.freshness(fetched, fetched + 24 * 60 * 60),
            CacheFreshness::Stale
        );
        assert_eq!(
            policy.freshness(fetched, fetched + 7 * 24 * 60 * 60),
            CacheFreshness::Stale
        );
        assert_eq!(
            policy.freshness(fetched, fetched + 7 * 24 * 60 * 60 + 1),
            CacheFreshness::Expired
        );
        assert_eq!(
            policy.freshness(fetched + 60, fetched),
            CacheFreshness::Fresh
        );
    }

    #[test]
    fn cache_entity_kinds_use_public_storage_names_only() {
        let kinds = [
            CacheEntityKind::Artist,
            CacheEntityKind::Album,
            CacheEntityKind::Track,
            CacheEntityKind::PublicPlaylist,
        ];
        let names: Vec<&str> = kinds.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(names, ["artist", "album", "track", "public_playlist"]);
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
    }

    #[test]
    fn cached_metadata_delegates_freshness_to_the_policy() {
        let policy = CachePolicy::standard();
        let entry = CachedMetadata {
            provider_id: "deezer".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "t1".to_owned(),
            payload_json: "{\"title\":\"Track\"}".to_owned(),
            size_bytes: 17,
            fetched_at: 1_000,
            last_used_at: 1_000,
        };
        assert_eq!(
            entry.freshness(&policy, 1_000 + 24 * 60 * 60),
            CacheFreshness::Stale
        );
        assert_eq!(
            entry.freshness(&policy, 1_000 + 7 * 24 * 60 * 60 + 1),
            CacheFreshness::Expired
        );
    }
}
