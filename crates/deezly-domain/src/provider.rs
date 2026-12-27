//! Provider port and audio stream contract (ADR 0006).

use std::fmt;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::capability::Capabilities;
use crate::error::ProviderError;
use crate::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use crate::model::{Account, Album, Artist, Playlist, RateBudget, SearchItem, Track};
use crate::page::{Cursor, Page};

/// Reader for ranged audio byte reads returned by a provider.
#[async_trait]
pub trait AudioReader: Send + Sync {
    /// Reads up to `length` bytes starting at byte offset `start`.
    ///
    /// Returns fewer bytes only at end of stream and an empty vector when
    /// `start` is at or past the end. A non-seekable source returns
    /// `ProviderError::Unsupported` for `start > 0`.
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError>;
}

/// Provider audio stream: metadata plus ranged reads; audio stays in memory.
pub struct AudioSource {
    length: Option<u64>,
    seekable: bool,
    codec_hint: Option<String>,
    reader: Box<dyn AudioReader>,
}

impl AudioSource {
    /// Creates an audio source from its metadata and reader.
    pub fn new(
        length: Option<u64>,
        seekable: bool,
        codec_hint: Option<String>,
        reader: impl AudioReader + 'static,
    ) -> Self {
        Self {
            length,
            seekable,
            codec_hint,
            reader: Box::new(reader),
        }
    }

    /// Declared stream length in bytes when known.
    #[must_use]
    pub const fn length(&self) -> Option<u64> {
        self.length
    }

    /// Whether ranged reads from arbitrary offsets are supported.
    #[must_use]
    pub const fn seekable(&self) -> bool {
        self.seekable
    }

    /// Codec hint for the decoder, when known.
    #[must_use]
    pub fn codec_hint(&self) -> Option<&str> {
        self.codec_hint.as_deref()
    }

    /// Reads up to `length` bytes starting at byte offset `start`.
    ///
    /// See [`AudioReader::read_range`] for the end-of-stream contract.
    pub async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        self.reader.read_range(start, length, cancel).await
    }
}

impl fmt::Debug for AudioSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AudioSource")
            .field("length", &self.length)
            .field("seekable", &self.seekable)
            .field("codec_hint", &self.codec_hint)
            .finish_non_exhaustive()
    }
}

/// Provider-agnostic music provider port (ADR 0006).
///
/// Every async operation takes a [`CancellationToken`]. When the token is
/// already cancelled, the operation returns `ProviderError::Unavailable` with a
/// cancellation cause; callers normally drop the future instead of reading the
/// result. Methods gated by a capability declared `Unsupported` must return
/// `ProviderError::Unsupported` without doing any I/O.
#[async_trait]
pub trait MusicProvider: Send + Sync {
    /// Stable provider identifier used in the registry, snapshots, and cache rows.
    fn id(&self) -> &str;

    /// Declares supported capabilities and quality tiers.
    fn capabilities(&self) -> Capabilities;

    /// Returns the self-imposed request budget, if any.
    fn rate_budget(&self) -> Option<RateBudget>;

    /// Validates a credential and returns the signed-in account.
    async fn authenticate(
        &self,
        credential: &str,
        cancel: &CancellationToken,
    ) -> Result<Account, ProviderError>;

    /// Returns the signed-in account profile.
    async fn account(&self, cancel: &CancellationToken) -> Result<Account, ProviderError>;

    /// Searches the provider catalogue.
    async fn search(
        &self,
        query: &str,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError>;

    /// Fetches artist metadata.
    async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError>;

    /// Fetches album metadata.
    async fn album(&self, id: &AlbumId, cancel: &CancellationToken)
    -> Result<Album, ProviderError>;

    /// Fetches track metadata.
    async fn track(&self, id: &TrackId, cancel: &CancellationToken)
    -> Result<Track, ProviderError>;

    /// Fetches playlist metadata.
    async fn playlist(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError>;

    /// Lists the tracks of a playlist, one page at a time.
    async fn playlist_tracks(
        &self,
        id: &PlaylistId,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError>;

    /// Lists the playlists of the signed-in account.
    async fn account_playlists(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Playlist>, ProviderError>;

    /// Creates a playlist in the signed-in account.
    async fn playlist_create(
        &self,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError>;

    /// Renames a playlist of the signed-in account.
    async fn playlist_update(
        &self,
        id: &PlaylistId,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError>;

    /// Deletes a playlist of the signed-in account.
    async fn playlist_delete(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError>;

    /// Lists the favourite tracks of the signed-in account.
    async fn favourites(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError>;

    /// Adds or removes a track in the account favourites.
    async fn set_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError>;

    /// Resolves a playable stream for a track and optional quality identifier.
    async fn resolve_audio(
        &self,
        track_id: &TrackId,
        quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError>;

    /// Returns lyrics for a track; unsupported in v1.
    async fn lyrics(
        &self,
        track_id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<String, ProviderError>;
}
