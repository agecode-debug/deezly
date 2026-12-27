//! Local library provider (secondary source).
//!
//! M2 provides [`FixtureProvider`], a synthetic in-memory test double: it
//! serves a deterministic read-only catalogue and seekable synthetic streams,
//! accesses no file system and no user data, and has no authentication, no
//! account playlists or favourites, no lyrics, no radio and no rate budget.
//! Local playlists and favourites are handled by the application and the local
//! store. M3 replaces its internals with the real file-backed local provider
//! (REQ-204): folder indexing, `lofty` tag reading and read-only file streams
//! (ADR 0005), without changing the domain or this provider's contract.

use std::io::{Error as IoError, ErrorKind};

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
pub const PROVIDER_ID: &str = "local";

/// Identifier of the single quality tier declared by the fixture provider.
pub const QUALITY_ID: &str = "local-source";

/// Number of items per page (small on purpose to exercise pagination).
pub const PAGE_SIZE: usize = 2;

/// Size of synthetic audio streams in bytes.
pub const AUDIO_BYTES: usize = 384;

const CURSOR_PREFIX: &str = "local:";

/// Synthetic in-memory local provider test double for M2.
#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureProvider;

impl FixtureProvider {
    /// Creates a fixture provider.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait]
impl MusicProvider for FixtureProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capabilities(&self) -> Capabilities {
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
                label_key: "quality.local.source".to_owned(),
                codec: "fixture-pcm".to_owned(),
                lossless: true,
                max_sample_rate_hz: Some(96_000),
                max_bit_depth: Some(24),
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
        check_cancel(cancel)?;
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Page::empty());
        }
        let items = search_items(&needle);
        paginate(&items, cursor)
    }

    async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        check_cancel(cancel)?;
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
        check_cancel(cancel)?;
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
        check_cancel(cancel)?;
        catalogue_tracks()
            .into_iter()
            .find(|track| track.id == *id)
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
        if !catalogue_tracks().iter().any(|track| track.id == *track_id) {
            return Err(not_found("track", track_id.as_str()));
        }
        if let Some(requested) = quality
            && requested != QUALITY_ID
        {
            return Err(ProviderError::invalid_content(IoError::new(
                ErrorKind::InvalidData,
                format!("unknown local fixture quality {requested}"),
            )));
        }
        let data = synthetic_audio(track_id.as_str());
        let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let reader = FixtureAudioReader { data };
        Ok(AudioSource::new(
            Some(length),
            true,
            Some("fixture-pcm".to_owned()),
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

struct FixtureAudioReader {
    data: Vec<u8>,
}

#[async_trait]
impl AudioReader for FixtureAudioReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        check_cancel(cancel)?;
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

fn check_cancel(cancel: &CancellationToken) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::cancelled());
    }
    Ok(())
}

fn catalogue_artists() -> Vec<Artist> {
    vec![
        Artist {
            id: ArtistId::new("local-artist-1"),
            name: "Local Ensemble".to_owned(),
        },
        Artist {
            id: ArtistId::new("local-artist-2"),
            name: "Fixture Quartet".to_owned(),
        },
    ]
}

fn catalogue_albums() -> Vec<Album> {
    vec![
        Album {
            id: AlbumId::new("local-album-1"),
            title: "Fixture Sessions".to_owned(),
            artist: "Local Ensemble".to_owned(),
            year: Some(2024),
            track_count: Some(3),
        },
        Album {
            id: AlbumId::new("local-album-2"),
            title: "Offline Sketches".to_owned(),
            artist: "Fixture Quartet".to_owned(),
            year: Some(2025),
            track_count: Some(2),
        },
    ]
}

fn catalogue_tracks() -> Vec<Track> {
    let entries = [
        (
            "local-track-1",
            "Local Dawn",
            "Local Ensemble",
            "Fixture Sessions",
            182_000,
        ),
        (
            "local-track-2",
            "Warm Signal",
            "Local Ensemble",
            "Fixture Sessions",
            194_000,
        ),
        (
            "local-track-3",
            "Static Field",
            "Local Ensemble",
            "Fixture Sessions",
            201_000,
        ),
        (
            "local-track-4",
            "Offline Sketch",
            "Fixture Quartet",
            "Offline Sketches",
            167_000,
        ),
        (
            "local-track-5",
            "Quiet Static",
            "Fixture Quartet",
            "Offline Sketches",
            210_000,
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

fn search_items(needle: &str) -> Vec<SearchItem> {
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
    items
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
            "foreign or malformed local cursor",
        )));
    };
    let offset = raw.parse::<usize>().map_err(|_| {
        ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "malformed local cursor offset",
        ))
    })?;
    if offset > total {
        return Err(ProviderError::invalid_content(IoError::new(
            ErrorKind::InvalidData,
            "local cursor offset out of range",
        )));
    }
    Ok(offset)
}

fn not_found(kind: &str, id: &str) -> ProviderError {
    ProviderError::unavailable(IoError::new(
        ErrorKind::NotFound,
        format!("local fixture {kind} not found: {id}"),
    ))
}

fn synthetic_audio(track_id: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(AUDIO_BYTES);
    data.extend_from_slice(b"DZLOCAL1");
    data.extend_from_slice(track_id.as_bytes());
    let mut value: u32 = 29;
    while data.len() < AUDIO_BYTES {
        value = value.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let byte = (value >> 24) & 0xFF;
        data.push(u8::try_from(byte).unwrap_or(0));
    }
    data.truncate(AUDIO_BYTES);
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_domain::error::ProviderErrorKind;

    fn token() -> CancellationToken {
        CancellationToken::new()
    }

    #[test]
    fn identity_and_capability_profile_differ_from_fake() {
        let provider = FixtureProvider::new();
        assert_eq!(provider.id(), "local");
        let capabilities = provider.capabilities();
        assert!(capabilities.catalogue.is_supported());
        assert!(capabilities.search.is_supported());
        assert!(capabilities.full_playback.is_supported());
        assert!(capabilities.audio_quality.is_supported());
        assert!(capabilities.pagination.is_supported());
        assert!(capabilities.previews.is_unsupported());
        assert!(capabilities.playlists.is_unsupported());
        assert!(capabilities.favourites.is_unsupported());
        assert!(capabilities.lyrics.is_unsupported());
        assert!(capabilities.radio.is_unsupported());
        assert!(capabilities.rate_budget.is_unsupported());
        assert!(capabilities.authentication.is_unsupported());
        assert_eq!(capabilities.qualities.len(), 1);
        assert_eq!(capabilities.qualities[0].id, QUALITY_ID);
        assert!(capabilities.qualities[0].lossless);
        assert!(capabilities.rate_budget_limit.is_none());
        assert_eq!(provider.rate_budget(), None);
    }

    #[tokio::test]
    async fn search_paginates_deterministically() {
        let provider = FixtureProvider::new();
        let cancel = token();
        let first = provider.search("local", None, &cancel).await.unwrap();
        assert_eq!(first.items.len(), PAGE_SIZE);
        assert_eq!(first.next.as_ref().map(Cursor::as_str), Some("local:2"));

        let mut keys = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            let page = provider.search("local", cursor, &cancel).await.unwrap();
            pages += 1;
            keys.extend(page.items.iter().map(SearchItem::key));
            match page.next {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(pages, 3);
        assert_eq!(keys.len(), 5);
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());

        let again = FixtureProvider::new()
            .search("local", None, &cancel)
            .await
            .unwrap();
        assert_eq!(again, first);
    }

    #[tokio::test]
    async fn search_handles_empty_queries_and_foreign_cursors() {
        let provider = FixtureProvider::new();
        let cancel = token();
        assert_eq!(
            provider.search("", None, &cancel).await.unwrap(),
            Page::empty()
        );
        assert_eq!(
            provider
                .search("no-such-entry-zzz", None, &cancel)
                .await
                .unwrap(),
            Page::empty()
        );
        let error = provider
            .search("local", Some(Cursor::new("fake:0")), &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
        let error = provider
            .search("local", Some(Cursor::new("local:999")), &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    }

    #[tokio::test]
    async fn catalogue_lookups_and_missing_ids() {
        let provider = FixtureProvider::new();
        let cancel = token();
        let track = provider
            .track(&TrackId::new("local-track-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(track.title, "Local Dawn");
        let album = provider
            .album(&AlbumId::new("local-album-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(album.title, "Fixture Sessions");
        let artist = provider
            .artist(&ArtistId::new("local-artist-1"), &cancel)
            .await
            .unwrap();
        assert_eq!(artist.name, "Local Ensemble");
        let error = provider
            .track(&TrackId::new("missing"), &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    }

    #[tokio::test]
    async fn unsupported_groups_return_unsupported() {
        let provider = FixtureProvider::new();
        let cancel = token();
        let playlist_id = PlaylistId::new("local-playlist-fixture");
        assert_eq!(
            provider
                .authenticate("cookie", &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider.account(&cancel).await.unwrap_err().kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .playlist(&playlist_id, &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .playlist_tracks(&playlist_id, None, &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .account_playlists(None, &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .playlist_create("x", &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .playlist_update(&playlist_id, "x", &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .playlist_delete(&playlist_id, &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider.favourites(None, &cancel).await.unwrap_err().kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .set_favourite(&TrackId::new("local-track-1"), true, &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
        assert_eq!(
            provider
                .lyrics(&TrackId::new("local-track-1"), &cancel)
                .await
                .unwrap_err()
                .kind(),
            ProviderErrorKind::Unsupported
        );
    }

    #[tokio::test]
    async fn audio_source_reads_ranges_and_rejects_unknown_inputs() {
        let provider = FixtureProvider::new();
        let cancel = token();
        let mut source = provider
            .resolve_audio(&TrackId::new("local-track-1"), Some(QUALITY_ID), &cancel)
            .await
            .unwrap();
        assert_eq!(source.length(), Some(u64::try_from(AUDIO_BYTES).unwrap()));
        assert!(source.seekable());
        assert_eq!(source.codec_hint(), Some("fixture-pcm"));
        let whole = source.read_range(0, AUDIO_BYTES, &cancel).await.unwrap();
        assert_eq!(whole.len(), AUDIO_BYTES);
        let slice = source.read_range(5, 7, &cancel).await.unwrap();
        assert_eq!(slice.as_slice(), &whole[5..12]);
        let end = u64::try_from(AUDIO_BYTES).unwrap();
        assert_eq!(source.read_range(end, 4, &cancel).await.unwrap().len(), 0);
        let past = end + 9;
        assert_eq!(source.read_range(past, 4, &cancel).await.unwrap().len(), 0);

        let error = provider
            .resolve_audio(&TrackId::new("missing"), None, &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        let error = provider
            .resolve_audio(&TrackId::new("local-track-1"), Some("other"), &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    }

    #[tokio::test]
    async fn cancelled_calls_return_unavailable() {
        let provider = FixtureProvider::new();
        let cancel = token();
        cancel.cancel();
        let error = provider.search("local", None, &cancel).await.unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        assert!(error.to_string().contains("cancel"));
        let error = provider
            .resolve_audio(&TrackId::new("local-track-1"), None, &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    }
}
