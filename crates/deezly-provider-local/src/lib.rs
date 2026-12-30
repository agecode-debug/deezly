//! File-backed local library provider (secondary source, REQ-204).
//!
//! The provider scans explicit folder roots into a [`LibraryIndex`] (ADR 0009),
//! reading tags and audio properties with `lofty` 0.26.0 for the formats of
//! ADR 0005 (FLAC, MP3, AAC-LC and ALAC in M4A, Ogg Vorbis, WAV). It serves a
//! deterministic catalogue, search and pagination derived from the index, and
//! hands off read-only ranged streams over the original files without copying
//! them (ADR 0005, ADR 0006). Missing tags use documented fallbacks: the title
//! falls back to the file stem, the artist to `Unknown artist`, and optional
//! fields stay empty. The single quality tier `local-original` serves the
//! original source file without transcoding; it does not claim lossless because
//! originals may be lossy (MP3, AAC, Ogg Vorbis). Unsupported groups stay
//! unsupported: no account playlists, favourites, lyrics, radio, authentication
//! or rate budget; local playlists and favourites are handled by the application
//! and the local store. Security-scoped bookmarks are carried to M4 (decision
//! M3-R4).

mod audio;
mod catalog;
mod scan;
#[cfg(test)]
mod tests;

use std::fmt;
use std::io::{Error as IoError, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use deezly_domain::capability::{Capabilities, Support};
use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{
    Account, Album, Artist, AudioQuality, AuthKind, Playlist, RateBudget, SearchItem, Track,
};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::provider::{AudioSource, MusicProvider};
use deezly_domain::store::{LibraryIndex, StoreError};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::audio::FileAudioReader;
use crate::catalog::{build_catalog, paginate};
use crate::scan::{ScanOutcome, scan_blocking};

/// Provider identifier used in registries and snapshots.
pub const PROVIDER_ID: &str = "local";

/// Identifier of the single quality tier: the original source file, no transcoding.
/// The tier does not claim lossless: originals may be MP3, AAC or Ogg Vorbis.
pub const QUALITY_ID: &str = "local-original";

/// Localisation key of the quality tier label.
pub const QUALITY_LABEL_KEY: &str = "quality.local.original";

/// Number of items per page.
pub const PAGE_SIZE: usize = 20;

const CURSOR_PREFIX: &str = "local:";

/// Declares the capabilities and quality tiers of the local provider.
#[must_use]
pub fn declared_capabilities() -> Capabilities {
    Capabilities {
        catalogue: Support::Supported,
        search: Support::Supported,
        full_playback: Support::Supported,
        previews: Support::Unsupported,
        playlists: Support::Unsupported,
        favourites: Support::Unsupported,
        lyrics: Support::Unsupported,
        audio_quality: Support::Supported,
        radio: Support::Unsupported,
        pagination: Support::Supported,
        rate_budget: Support::Unsupported,
        authentication: Support::Unsupported,
        qualities: vec![AudioQuality {
            id: QUALITY_ID.to_owned(),
            label_key: QUALITY_LABEL_KEY.to_owned(),
            codec: "source".to_owned(),
            // Original files may be lossy (MP3, AAC, Vorbis): no lossless claim.
            lossless: false,
            max_sample_rate_hz: None,
            max_bit_depth: None,
        }],
        rate_budget_limit: None,
        auth_kind: AuthKind::None,
    }
}

/// Report of one folder scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    /// Identifier of the scanned folder in the index.
    pub folder_id: String,
    /// Canonical folder path shown to the listener.
    pub display_path: String,
    /// Number of indexed tracks written to the index.
    pub indexed_tracks: usize,
    /// Number of entries skipped (unsupported, corrupt, symlink, unreadable).
    pub skipped_entries: usize,
}

/// File-backed local library provider.
pub struct LocalProvider {
    index: Arc<dyn LibraryIndex>,
}

impl fmt::Debug for LocalProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocalProvider")
            .field("provider_id", &PROVIDER_ID)
            .finish_non_exhaustive()
    }
}

impl LocalProvider {
    /// Creates a provider backed by `index`.
    #[must_use]
    pub fn new(index: Arc<dyn LibraryIndex>) -> Self {
        Self { index }
    }

    /// Scans the folder root `root` and replaces its indexed tracks.
    ///
    /// Supported files are read with `lofty`; unreadable, corrupt, unsupported
    /// or escaping entries are skipped and counted in the report. A rescan is
    /// idempotent and removes tracks whose files disappeared. The folder record
    /// and its tracks are written in two index calls; if the second fails, the
    /// previous tracks stay indexed and the next scan repairs the folder.
    pub async fn scan_folder(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<ScanReport, ProviderError> {
        check_cancel(cancel)?;
        let root = root.to_path_buf();
        let token = cancel.clone();
        let outcome = tokio::task::spawn_blocking(move || scan_blocking(&root, &token))
            .await
            .map_err(|error| {
                ProviderError::unavailable(IoError::other(format!("scan task failed: {error}")))
            })??;
        check_cancel(cancel)?;
        let ScanOutcome {
            folder,
            tracks,
            skipped_entries,
        } = outcome;
        self.index
            .upsert_folder(&folder)
            .await
            .map_err(index_error)?;
        self.index
            .replace_folder_tracks(&folder.id, &tracks)
            .await
            .map_err(index_error)?;
        Ok(ScanReport {
            folder_id: folder.id,
            display_path: folder.display_path,
            indexed_tracks: tracks.len(),
            skipped_entries,
        })
    }

    async fn load_catalog(&self) -> Result<catalog::Catalog, ProviderError> {
        let tracks = self.index.list_tracks().await.map_err(index_error)?;
        Ok(build_catalog(tracks))
    }
}

#[async_trait]
impl MusicProvider for LocalProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capabilities(&self) -> Capabilities {
        declared_capabilities()
    }

    fn rate_budget(&self) -> Option<RateBudget> {
        None
    }

    async fn authenticate(
        &self,
        _credential: &str,
        _cancel: &CancellationToken,
    ) -> Result<Account, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn account(&self, _cancel: &CancellationToken) -> Result<Account, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn search(
        &self,
        query: &str,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        check_cancel(cancel)?;
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Page::empty());
        }
        let catalogue = self.load_catalog().await?;
        let items = catalogue.search_items(&needle);
        paginate(&items, cursor)
    }

    async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        check_cancel(cancel)?;
        self.load_catalog()
            .await?
            .artists
            .into_iter()
            .find(|artist| artist.id == *id)
            .ok_or_else(|| not_found("artist", id.as_str()))
    }

    async fn album(
        &self,
        id: &AlbumId,
        cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        check_cancel(cancel)?;
        self.load_catalog()
            .await?
            .albums
            .into_iter()
            .find(|album| album.id == *id)
            .ok_or_else(|| not_found("album", id.as_str()))
    }

    async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        check_cancel(cancel)?;
        let tracks = self.index.list_tracks().await.map_err(index_error)?;
        tracks
            .iter()
            .find(|track| track.id == *id)
            .map(deezly_domain::store::IndexedTrack::to_track)
            .ok_or_else(|| not_found("track", id.as_str()))
    }

    async fn playlist(
        &self,
        _id: &PlaylistId,
        _cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn playlist_tracks(
        &self,
        _id: &PlaylistId,
        _cursor: Option<Cursor>,
        _cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn account_playlists(
        &self,
        _cursor: Option<Cursor>,
        _cancel: &CancellationToken,
    ) -> Result<Page<Playlist>, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn playlist_create(
        &self,
        _title: &str,
        _cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn playlist_update(
        &self,
        _id: &PlaylistId,
        _title: &str,
        _cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn playlist_delete(
        &self,
        _id: &PlaylistId,
        _cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn favourites(
        &self,
        _cursor: Option<Cursor>,
        _cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn set_favourite(
        &self,
        _track_id: &TrackId,
        _favourite: bool,
        _cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn resolve_audio(
        &self,
        track_id: &TrackId,
        quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError> {
        check_cancel(cancel)?;
        if let Some(requested) = quality
            && requested != QUALITY_ID
        {
            return Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::InvalidData,
                format!("unknown local quality {requested}"),
            )));
        }
        let tracks = self.index.list_tracks().await.map_err(index_error)?;
        let track = tracks
            .into_iter()
            .find(|track| track.id == *track_id)
            .ok_or_else(|| not_found("track", track_id.as_str()))?;
        check_cancel(cancel)?;
        let folders = self.index.list_folders().await.map_err(index_error)?;
        let folder = folders
            .into_iter()
            .find(|folder| folder.id == track.folder_id)
            .ok_or_else(|| {
                ProviderError::unavailable(IoError::new(
                    ErrorKind::NotFound,
                    format!("local folder not found for track {}", track.id),
                ))
            })?;
        if !is_safe_relative_path(&track.relative_path) {
            return Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::InvalidData,
                "indexed track path is not relative to its folder",
            )));
        }
        let canonical_root = tokio::fs::canonicalize(PathBuf::from(&folder.display_path))
            .await
            .map_err(ProviderError::unavailable)?;
        let canonical_file = tokio::fs::canonicalize(canonical_root.join(&track.relative_path))
            .await
            .map_err(ProviderError::unavailable)?;
        if !canonical_file.starts_with(&canonical_root) {
            return Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::PermissionDenied,
                "local track path escapes its folder root",
            )));
        }
        let file = tokio::fs::File::open(&canonical_file)
            .await
            .map_err(ProviderError::unavailable)?;
        let length = file
            .metadata()
            .await
            .map_err(ProviderError::unavailable)?
            .len();
        check_cancel(cancel)?;
        Ok(AudioSource::new(
            Some(length),
            true,
            Some(track.codec),
            FileAudioReader::new(file),
        ))
    }

    async fn lyrics(
        &self,
        _track_id: &TrackId,
        _cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::unsupported())
    }
}

pub(crate) fn check_cancel(cancel: &CancellationToken) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::cancelled());
    }
    Ok(())
}

pub(crate) fn is_safe_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !Path::new(path).is_absolute()
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn index_error(error: StoreError) -> ProviderError {
    ProviderError::unavailable(error)
}

fn not_found(kind: &str, id: &str) -> ProviderError {
    ProviderError::unavailable(IoError::new(
        ErrorKind::NotFound,
        format!("local {kind} not found: {id}"),
    ))
}
