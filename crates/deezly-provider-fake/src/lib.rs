//! Fictitious in-memory provider for development and tests (REQ-201).
//!
//! The provider is deterministic, needs no network and no credential, and
//! passes the shared contract suite (`deezly-provider-contract`, ADR 0006).
//! Fault-injection hooks return the normalised errors used by the contract
//! fault cases. `FakeProvider` keeps mutable playlists and favourites in
//! memory, so a fresh instance is used per test.

use std::io::{Error as IoError, ErrorKind};
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use deezly_domain::capability::{Capabilities, Support};
use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{
    Account, Album, Artist, AudioQuality, AuthKind, Playlist, SearchItem, Track,
};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::provider::{AudioReader, AudioSource, MusicProvider};
use tokio_util::sync::CancellationToken;

/// Provider identifier used in registries and snapshots.
pub const PROVIDER_ID: &str = "fake";

/// Identifier of the single quality tier declared by the fake provider.
pub const QUALITY_ID: &str = "fake-standard";

/// Number of items per page (small on purpose to exercise pagination).
pub const PAGE_SIZE: usize = 2;

/// Size of synthetic audio streams in bytes.
pub const AUDIO_BYTES: usize = 512;

const CURSOR_PREFIX: &str = "fake:";

/// Fault-injection hooks of the fake provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Network timeout.
    Timeout,
    /// Rate limit with a provider delay.
    RateLimit {
        /// Delay requested by the provider.
        retry_after: Duration,
    },
    /// Invalid, expired, or revoked session.
    AuthExpired,
    /// Malformed response content.
    InvalidContent,
    /// Failure when resolving or reading the audio stream.
    StreamFailure,
}

/// Deterministic in-memory music provider.
#[derive(Debug)]
pub struct FakeProvider {
    fault: Option<Fault>,
    state: Mutex<FakeState>,
}

#[derive(Debug)]
struct FakeState {
    playlists: Vec<FakePlaylist>,
    favourites: Vec<TrackId>,
    next_playlist_number: u32,
}

#[derive(Debug, Clone)]
struct FakePlaylist {
    id: PlaylistId,
    title: String,
    track_ids: Vec<TrackId>,
}

impl FakeProvider {
    /// Creates a healthy fake provider with deterministic data.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fault: None,
            state: Mutex::new(initial_state()),
        }
    }

    /// Creates a fake provider that injects `fault` on supported operations.
    #[must_use]
    pub fn with_fault(fault: Fault) -> Self {
        Self {
            fault: Some(fault),
            state: Mutex::new(initial_state()),
        }
    }

    fn check_cancel_and_fault(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        match self.fault {
            None | Some(Fault::StreamFailure) => Ok(()),
            Some(Fault::Timeout) => Err(ProviderError::network(IoError::new(
                ErrorKind::TimedOut,
                "fake provider timeout",
            ))),
            Some(Fault::RateLimit { retry_after }) => Err(ProviderError::rate_limited(
                IoError::other("fake provider rate limit"),
                Some(retry_after),
            )),
            Some(Fault::AuthExpired) => Err(ProviderError::auth_expired(IoError::other(
                "fake provider session expired",
            ))),
            Some(Fault::InvalidContent) => Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::InvalidData,
                "fake provider malformed content",
            ))),
        }
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, FakeState>, ProviderError> {
        self.state
            .lock()
            .map_err(|_| ProviderError::unavailable(IoError::other("fake state lock poisoned")))
    }
}

impl Default for FakeProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MusicProvider for FakeProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            catalogue: Support::Supported,
            search: Support::Supported,
            full_playback: Support::Supported,
            previews: Support::Unsupported,
            playlists: Support::Supported,
            favourites: Support::Supported,
            lyrics: Support::Unsupported,
            audio_quality: Support::Supported,
            radio: Support::Unsupported,
            pagination: Support::Supported,
            rate_budget: Support::Unsupported,
            authentication: Support::Unsupported,
            qualities: vec![AudioQuality {
                id: QUALITY_ID.to_owned(),
                label_key: "quality.fake.standard".to_owned(),
                codec: "fake-pcm".to_owned(),
                lossless: false,
                max_sample_rate_hz: Some(44_100),
                max_bit_depth: Some(16),
            }],
            rate_budget_limit: None,
            auth_kind: AuthKind::None,
        }
    }

    fn rate_budget(&self) -> Option<deezly_domain::model::RateBudget> {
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
        self.check_cancel_and_fault(cancel)?;
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Page::empty());
        }
        let items = {
            let state = self.lock_state()?;
            search_items(&needle, &state)
        };
        paginate(&items, cursor)
    }

    async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        catalogue_artists()
            .into_iter()
            .find(|artist| artist.id == *id)
            .ok_or_else(|| not_found("artist", id.as_str()))
    }

    async fn album(
        &self,
        id: &AlbumId,
        cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        catalogue_albums()
            .into_iter()
            .find(|album| album.id == *id)
            .ok_or_else(|| not_found("album", id.as_str()))
    }

    async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        catalogue_tracks()
            .into_iter()
            .find(|track| track.id == *id)
            .ok_or_else(|| not_found("track", id.as_str()))
    }

    async fn playlist(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let state = self.lock_state()?;
        state
            .playlists
            .iter()
            .find(|playlist| playlist.id == *id)
            .map(playlist_metadata)
            .ok_or_else(|| not_found("playlist", id.as_str()))
    }

    async fn playlist_tracks(
        &self,
        id: &PlaylistId,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let track_ids = {
            let state = self.lock_state()?;
            state
                .playlists
                .iter()
                .find(|playlist| playlist.id == *id)
                .map(|playlist| playlist.track_ids.clone())
                .ok_or_else(|| not_found("playlist", id.as_str()))?
        };
        let catalogue = catalogue_tracks();
        let mut tracks = Vec::with_capacity(track_ids.len());
        for track_id in &track_ids {
            let track = catalogue
                .iter()
                .find(|track| track.id == *track_id)
                .ok_or_else(|| {
                    ProviderError::invalid_content(IoError::new(
                        ErrorKind::InvalidData,
                        "fake playlist references an unknown track",
                    ))
                })?;
            tracks.push(track.clone());
        }
        paginate(&tracks, cursor)
    }

    async fn account_playlists(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Playlist>, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let playlists: Vec<Playlist> = self
            .lock_state()?
            .playlists
            .iter()
            .map(playlist_metadata)
            .collect();
        paginate(&playlists, cursor)
    }

    async fn playlist_create(
        &self,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let trimmed = require_title(title)?;
        let mut state = self.lock_state()?;
        let number = state.next_playlist_number;
        state.next_playlist_number = number.saturating_add(1);
        let playlist = FakePlaylist {
            id: PlaylistId::new(format!("fake-playlist-{number}")),
            title: trimmed.to_owned(),
            track_ids: Vec::new(),
        };
        let metadata = playlist_metadata(&playlist);
        state.playlists.push(playlist);
        drop(state);
        Ok(metadata)
    }

    async fn playlist_update(
        &self,
        id: &PlaylistId,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let trimmed = require_title(title)?;
        let mut state = self.lock_state()?;
        let playlist = state
            .playlists
            .iter_mut()
            .find(|playlist| playlist.id == *id)
            .ok_or_else(|| not_found("playlist", id.as_str()))?;
        trimmed.clone_into(&mut playlist.title);
        let metadata = playlist_metadata(playlist);
        drop(state);
        Ok(metadata)
    }

    async fn playlist_delete(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let mut state = self.lock_state()?;
        let Some(position) = state
            .playlists
            .iter()
            .position(|playlist| playlist.id == *id)
        else {
            return Err(not_found("playlist", id.as_str()));
        };
        state.playlists.remove(position);
        drop(state);
        Ok(())
    }

    async fn favourites(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        let favourite_ids = self.lock_state()?.favourites.clone();
        let catalogue = catalogue_tracks();
        let mut tracks = Vec::with_capacity(favourite_ids.len());
        for track_id in &favourite_ids {
            if let Some(track) = catalogue.iter().find(|track| track.id == *track_id) {
                tracks.push(track.clone());
            }
        }
        paginate(&tracks, cursor)
    }

    async fn set_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        self.check_cancel_and_fault(cancel)?;
        if !catalogue_tracks().iter().any(|track| track.id == *track_id) {
            return Err(not_found("track", track_id.as_str()));
        }
        let mut state = self.lock_state()?;
        if favourite {
            if !state.favourites.contains(track_id) {
                state.favourites.push(track_id.clone());
            }
        } else {
            state.favourites.retain(|candidate| candidate != track_id);
        }
        drop(state);
        Ok(())
    }

    async fn resolve_audio(
        &self,
        track_id: &TrackId,
        quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        if self.fault == Some(Fault::StreamFailure) {
            return Err(ProviderError::invalid_content(IoError::other(
                "fake stream failure",
            )));
        }
        self.check_cancel_and_fault(cancel)?;
        if !catalogue_tracks().iter().any(|track| track.id == *track_id) {
            return Err(not_found("track", track_id.as_str()));
        }
        if let Some(requested) = quality
            && requested != QUALITY_ID
        {
            return Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::InvalidData,
                format!("unknown fake quality {requested}"),
            )));
        }
        let data = synthetic_audio(track_id.as_str());
        let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let reader = FakeAudioReader { data };
        Ok(AudioSource::new(
            Some(length),
            true,
            Some("fake-pcm".to_owned()),
            reader,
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

struct FakeAudioReader {
    data: Vec<u8>,
}

#[async_trait]
impl AudioReader for FakeAudioReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let Ok(start_usize) = usize::try_from(start) else {
            return Ok(Vec::new());
        };
        if start_usize >= self.data.len() {
            return Ok(Vec::new());
        }
        let end = start_usize.saturating_add(length).min(self.data.len());
        Ok(self.data[start_usize..end].to_vec())
    }
}

fn initial_state() -> FakeState {
    FakeState {
        playlists: vec![
            FakePlaylist {
                id: PlaylistId::new("playlist-1"),
                title: "Aurora Mix".to_owned(),
                track_ids: vec![
                    TrackId::new("track-1"),
                    TrackId::new("track-2"),
                    TrackId::new("track-4"),
                ],
            },
            FakePlaylist {
                id: PlaylistId::new("playlist-2"),
                title: "Choir Sessions".to_owned(),
                track_ids: vec![
                    TrackId::new("track-6"),
                    TrackId::new("track-7"),
                    TrackId::new("track-8"),
                ],
            },
        ],
        favourites: Vec::new(),
        next_playlist_number: 3,
    }
}

fn catalogue_artists() -> Vec<Artist> {
    vec![
        Artist {
            id: ArtistId::new("artist-1"),
            name: "Aurora Fields".to_owned(),
        },
        Artist {
            id: ArtistId::new("artist-2"),
            name: "Basalt Choir".to_owned(),
        },
        Artist {
            id: ArtistId::new("artist-3"),
            name: "Cedar Lines".to_owned(),
        },
    ]
}

fn catalogue_albums() -> Vec<Album> {
    vec![
        Album {
            id: AlbumId::new("album-1"),
            title: "Morning Signals".to_owned(),
            artist: "Aurora Fields".to_owned(),
            year: Some(2021),
            track_count: Some(5),
        },
        Album {
            id: AlbumId::new("album-2"),
            title: "Night Geometry".to_owned(),
            artist: "Aurora Fields".to_owned(),
            year: Some(2023),
            track_count: Some(2),
        },
        Album {
            id: AlbumId::new("album-3"),
            title: "Low Tides".to_owned(),
            artist: "Basalt Choir".to_owned(),
            year: Some(2020),
            track_count: Some(2),
        },
        Album {
            id: AlbumId::new("album-4"),
            title: "Paper Lanterns".to_owned(),
            artist: "Cedar Lines".to_owned(),
            year: Some(2022),
            track_count: Some(1),
        },
    ]
}

fn catalogue_tracks() -> Vec<Track> {
    let entries = [
        (
            "track-1",
            "Aurora Line",
            "Aurora Fields",
            "Morning Signals",
            201_000,
        ),
        (
            "track-2",
            "First Signal",
            "Aurora Fields",
            "Morning Signals",
            185_000,
        ),
        (
            "track-3",
            "Morning Glass",
            "Aurora Fields",
            "Morning Signals",
            192_000,
        ),
        (
            "track-4",
            "Static Bloom",
            "Aurora Fields",
            "Night Geometry",
            214_000,
        ),
        (
            "track-5",
            "Night Geometry",
            "Aurora Fields",
            "Night Geometry",
            230_000,
        ),
        (
            "track-6",
            "Low Tide Echo",
            "Basalt Choir",
            "Low Tides",
            175_000,
        ),
        (
            "track-7",
            "Salt Choir",
            "Basalt Choir",
            "Low Tides",
            188_000,
        ),
        (
            "track-8",
            "Paper Lantern",
            "Cedar Lines",
            "Paper Lanterns",
            204_000,
        ),
    ];
    entries
        .into_iter()
        .map(|(id, title, artist, album, duration_ms)| Track {
            id: TrackId::new(id),
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: Some(album.to_owned()),
            duration_ms: Some(duration_ms),
        })
        .collect()
}

fn search_items(needle: &str, state: &FakeState) -> Vec<SearchItem> {
    let mut items = Vec::new();
    for track in catalogue_tracks() {
        let matches = track.title.to_lowercase().contains(needle)
            || track.artist.to_lowercase().contains(needle)
            || track
                .album
                .as_deref()
                .is_some_and(|album| album.to_lowercase().contains(needle));
        if matches {
            items.push(SearchItem::Track(track));
        }
    }
    for album in catalogue_albums() {
        let matches = album.title.to_lowercase().contains(needle)
            || album.artist.to_lowercase().contains(needle);
        if matches {
            items.push(SearchItem::Album(album));
        }
    }
    for artist in catalogue_artists() {
        if artist.name.to_lowercase().contains(needle) {
            items.push(SearchItem::Artist(artist));
        }
    }
    for playlist in &state.playlists {
        if playlist.title.to_lowercase().contains(needle) {
            items.push(SearchItem::Playlist(playlist_metadata(playlist)));
        }
    }
    items
}

fn playlist_metadata(playlist: &FakePlaylist) -> Playlist {
    Playlist {
        id: playlist.id.clone(),
        title: playlist.title.clone(),
        description: None,
        track_count: Some(u32::try_from(playlist.track_ids.len()).unwrap_or(u32::MAX)),
    }
}

fn paginate<T: Clone>(items: &[T], cursor: Option<Cursor>) -> Result<Page<T>, ProviderError> {
    let offset = parse_cursor(cursor, items.len())?;
    let end = offset.saturating_add(PAGE_SIZE).min(items.len());
    let page_items = items[offset..end].to_vec();
    let next = if end < items.len() {
        Some(Cursor::new(format!("{CURSOR_PREFIX}{end}")))
    } else {
        None
    };
    Ok(Page::new(page_items, next))
}

fn parse_cursor(cursor: Option<Cursor>, total: usize) -> Result<usize, ProviderError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let Some(raw) = cursor.as_str().strip_prefix(CURSOR_PREFIX) else {
        return Err(ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "foreign or malformed fake cursor",
        )));
    };
    let offset = raw.parse::<usize>().map_err(|_| {
        ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "malformed fake cursor offset",
        ))
    })?;
    if offset > total {
        return Err(ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "fake cursor offset out of range",
        )));
    }
    Ok(offset)
}

fn require_title(title: &str) -> Result<&str, ProviderError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "playlist title is empty",
        )));
    }
    Ok(trimmed)
}

fn not_found(kind: &str, id: &str) -> ProviderError {
    ProviderError::unavailable(IoError::new(
        ErrorKind::NotFound,
        format!("fake {kind} not found: {id}"),
    ))
}

fn synthetic_audio(track_id: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(AUDIO_BYTES);
    data.extend_from_slice(b"DZFAKE01");
    data.extend_from_slice(track_id.as_bytes());
    let mut value: u32 = 17;
    while data.len() < AUDIO_BYTES {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let byte = (value >> 24) & 0xFF;
        data.push(u8::try_from(byte).unwrap_or(0));
    }
    data.truncate(AUDIO_BYTES);
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_domain::model::Account;

    fn token() -> CancellationToken {
        CancellationToken::new()
    }

    fn collect_ids(page: &Page<Track>) -> Vec<String> {
        page.items
            .iter()
            .map(|track| track.id.as_str().to_owned())
            .collect()
    }

    #[test]
    fn identity_and_capability_profile_are_stable() {
        let provider = FakeProvider::new();
        assert_eq!(provider.id(), "fake");
        let capabilities = provider.capabilities();
        assert!(capabilities.catalogue.is_supported());
        assert!(capabilities.search.is_supported());
        assert!(capabilities.full_playback.is_supported());
        assert!(capabilities.playlists.is_supported());
        assert!(capabilities.favourites.is_supported());
        assert!(capabilities.audio_quality.is_supported());
        assert!(capabilities.pagination.is_supported());
        assert!(capabilities.previews.is_unsupported());
        assert!(capabilities.lyrics.is_unsupported());
        assert!(capabilities.radio.is_unsupported());
        assert!(capabilities.rate_budget.is_unsupported());
        assert!(capabilities.authentication.is_unsupported());
        assert_eq!(capabilities.qualities.len(), 1);
        assert_eq!(capabilities.qualities[0].id, QUALITY_ID);
        assert!(capabilities.rate_budget_limit.is_none());
        assert_eq!(provider.rate_budget(), None);
    }

    #[tokio::test]
    async fn search_paginates_deterministically_by_two() {
        let provider = FakeProvider::new();
        let cancel = token();
        let first = provider.search("aurora", None, &cancel).await.unwrap();
        assert_eq!(first.items.len(), PAGE_SIZE);
        assert_eq!(first.next.as_ref().map(Cursor::as_str), Some("fake:2"));
        let page_two = provider
            .search("aurora", first.next.clone(), &cancel)
            .await
            .unwrap();
        assert_eq!(page_two.items.len(), PAGE_SIZE);
        assert_eq!(page_two.next.as_ref().map(Cursor::as_str), Some("fake:4"));

        let mut keys = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            let page = provider.search("aurora", cursor, &cancel).await.unwrap();
            pages += 1;
            keys.extend(page.items.iter().map(SearchItem::key));
            match page.next {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(pages, 5);
        assert_eq!(keys.len(), 9);
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());

        let second_run = FakeProvider::new();
        let again = second_run.search("aurora", None, &cancel).await.unwrap();
        assert_eq!(again, first);
    }

    #[tokio::test]
    async fn search_handles_empty_unknown_and_foreign_cursor() {
        let provider = FakeProvider::new();
        let cancel = token();
        assert_eq!(
            provider.search("", None, &cancel).await.unwrap(),
            Page::empty()
        );
        assert_eq!(
            provider.search("   ", None, &cancel).await.unwrap(),
            Page::empty()
        );
        assert_eq!(
            provider
                .search("no-such-artist-zzz", None, &cancel)
                .await
                .unwrap(),
            Page::empty()
        );
        let foreign = provider
            .search("aurora", Some(Cursor::new("other:2")), &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            foreign.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
        let out_of_range = provider
            .search("aurora", Some(Cursor::new("fake:999")), &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            out_of_range.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[tokio::test]
    async fn metadata_lookups_return_entities_or_unavailable() {
        let provider = FakeProvider::new();
        let cancel = token();
        let track = provider
            .track(&TrackId::new("track-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(track.title, "Aurora Line");
        let album = provider
            .album(&AlbumId::new("album-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(album.title, "Morning Signals");
        let artist = provider
            .artist(&ArtistId::new("artist-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(artist.name, "Aurora Fields");
        let playlist = provider
            .playlist(&PlaylistId::new("playlist-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(playlist.track_count, Some(3));
        assert_eq!(
            provider
                .track(&TrackId::new("missing"), &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
    }

    #[tokio::test]
    async fn playlist_tracks_paginate() {
        let provider = FakeProvider::new();
        let cancel = token();
        let first = provider
            .playlist_tracks(&PlaylistId::new("playlist-1"), None, &cancel)
            .await
            .unwrap();
        assert_eq!(collect_ids(&first), ["track-1", "track-2"]);
        let second = provider
            .playlist_tracks(&PlaylistId::new("playlist-1"), first.next.clone(), &cancel)
            .await
            .unwrap();
        assert_eq!(collect_ids(&second), ["track-4"]);
        assert!(second.next.is_none());
    }

    #[tokio::test]
    async fn playlist_mutations_update_the_account_listing() {
        let provider = FakeProvider::new();
        let cancel = token();
        let created = provider
            .playlist_create("  New list ", &cancel)
            .await
            .unwrap();
        assert_eq!(created.title, "New list");
        assert_eq!(created.track_count, Some(0));
        let updated = provider
            .playlist_update(&created.id, "Renamed", &cancel)
            .await
            .unwrap();
        assert_eq!(updated.title, "Renamed");
        assert_eq!(updated.id, created.id);
        let page = provider.account_playlists(None, &cancel).await.unwrap();
        assert_eq!(page.items.len(), PAGE_SIZE);
        assert!(page.next.is_some());
        provider
            .playlist_delete(&created.id, &cancel)
            .await
            .unwrap();
        assert_eq!(
            provider
                .playlist_delete(&created.id, &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
        assert_eq!(
            provider
                .playlist_create(" ", &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[tokio::test]
    async fn favourites_toggle_and_list() {
        let provider = FakeProvider::new();
        let cancel = token();
        assert_eq!(
            provider.favourites(None, &cancel).await.unwrap(),
            Page::empty()
        );
        provider
            .set_favourite(&TrackId::new("track-2"), true, &cancel)
            .await
            .unwrap();
        provider
            .set_favourite(&TrackId::new("track-2"), true, &cancel)
            .await
            .unwrap();
        let page = provider.favourites(None, &cancel).await.unwrap();
        assert_eq!(collect_ids(&page), ["track-2"]);
        provider
            .set_favourite(&TrackId::new("track-2"), false, &cancel)
            .await
            .unwrap();
        assert_eq!(
            provider.favourites(None, &cancel).await.unwrap(),
            Page::empty()
        );
        assert_eq!(
            provider
                .set_favourite(&TrackId::new("missing"), true, &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
    }

    #[tokio::test]
    async fn audio_source_reads_ranges_and_handles_end_of_stream() {
        let provider = FakeProvider::new();
        let cancel = token();
        let mut source = provider
            .resolve_audio(&TrackId::new("track-1"), Some(QUALITY_ID), &cancel)
            .await
            .unwrap();
        assert_eq!(source.length(), Some(u64::try_from(AUDIO_BYTES).unwrap()));
        assert!(source.seekable());
        assert_eq!(source.codec_hint(), Some("fake-pcm"));
        let first = source.read_range(0, 8, &cancel).await.unwrap();
        assert_eq!(first.len(), 8);
        let whole = source.read_range(0, AUDIO_BYTES, &cancel).await.unwrap();
        assert_eq!(whole.len(), AUDIO_BYTES);
        assert_eq!(&whole[..8], first.as_slice());
        let middle = source.read_range(10, 5, &cancel).await.unwrap();
        assert_eq!(middle.as_slice(), &whole[10..15]);
        let tail_start = u64::try_from(AUDIO_BYTES - 3).unwrap();
        let tail = source.read_range(tail_start, 8, &cancel).await.unwrap();
        assert_eq!(tail.as_slice(), &whole[AUDIO_BYTES - 3..]);
        let end = u64::try_from(AUDIO_BYTES).unwrap();
        assert_eq!(source.read_range(end, 8, &cancel).await.unwrap().len(), 0);
        let past_end = u64::try_from(AUDIO_BYTES + 50).unwrap();
        assert_eq!(
            source.read_range(past_end, 8, &cancel).await.unwrap().len(),
            0
        );
        let cancelled = token();
        cancelled.cancel();
        assert_eq!(
            source
                .read_range(0, 4, &cancelled)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
    }

    #[tokio::test]
    async fn resolve_audio_rejects_unknown_track_and_quality() {
        let provider = FakeProvider::new();
        let cancel = token();
        assert_eq!(
            provider
                .resolve_audio(&TrackId::new("missing"), None, &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
        assert_eq!(
            provider
                .resolve_audio(&TrackId::new("track-1"), Some("unknown"), &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[tokio::test]
    async fn unsupported_operations_return_unsupported() {
        let provider = FakeProvider::new();
        let cancel = token();
        assert_eq!(
            provider
                .authenticate("cookie", &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider.account(&cancel).await.unwrap_err().kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .lyrics(&TrackId::new("track-1"), &cancel)
                .await
                .unwrap_err()
                .kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
    }

    async fn search_with_fault(
        fault: Fault,
        cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        FakeProvider::with_fault(fault)
            .search("aurora", None, cancel)
            .await
    }

    #[tokio::test]
    async fn faults_map_to_the_normalised_error_set() {
        let cancel = token();
        let error = search_with_fault(Fault::Timeout, &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Network
        );
        assert!(std::error::Error::source(&error).is_some());

        let error = search_with_fault(
            Fault::RateLimit {
                retry_after: Duration::from_secs(9),
            },
            &cancel,
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::RateLimited
        );
        assert_eq!(error.retry_after(), Some(Duration::from_secs(9)));

        let error = search_with_fault(Fault::AuthExpired, &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::AuthExpired
        );

        let error = search_with_fault(Fault::InvalidContent, &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );

        let provider = FakeProvider::with_fault(Fault::StreamFailure);
        let stream_error = provider
            .resolve_audio(&TrackId::new("track-1"), None, &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            stream_error.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[tokio::test]
    async fn cancelled_calls_return_unavailable_with_cancellation_cause() {
        let provider = FakeProvider::new();
        let cancel = token();
        cancel.cancel();
        let error = provider.search("aurora", None, &cancel).await.unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
        assert!(error.to_string().contains("cancel"));
        let error = provider
            .resolve_audio(&TrackId::new("track-1"), None, &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
    }

    #[tokio::test]
    async fn supported_operations_do_not_return_unsupported_for_valid_input() {
        let provider = FakeProvider::new();
        let cancel = token();
        assert!(provider.search("aurora", None, &cancel).await.is_ok());
        assert!(
            provider
                .track(&TrackId::new("track-1"), &cancel)
                .await
                .is_ok()
        );
        assert!(provider.account_playlists(None, &cancel).await.is_ok());
        assert!(provider.favourites(None, &cancel).await.is_ok());
        let account: Result<Account, ProviderError> = provider.account(&cancel).await;
        assert!(account.is_err());
    }
}
