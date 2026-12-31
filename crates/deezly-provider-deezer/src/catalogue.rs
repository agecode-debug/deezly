//! Public Deezer catalogue and search client (`api.deezer.com`, no cookies).

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal items in a private module; pub would trip unreachable_pub"
)]

use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{Album, Artist, Playlist, SearchItem, Track};
use deezly_domain::page::{Cursor, Page};
use reqwest::Method;
use reqwest::header::{ACCEPT_LANGUAGE, HeaderValue};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::config::DeezerConfig;
use crate::error::DeezerError;
use crate::http::{
    ErrorDomain, HttpRequestTemplate, Transport, config_error, ensure_allowed_url,
    read_json_bounded, status_error,
};
use crate::session::{envelope_error, value_i64};

/// Number of items per public API or local gateway page.
pub(crate) const PAGE_SIZE: usize = 25;
const MAX_PUBLIC_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const SEARCH_CURSOR_PREFIX: &str = "deezer:search:";
const PLAYLIST_TRACKS_CURSOR_PREFIX: &str = "deezer:playlist-tracks:";

/// Public catalogue client backed by the configured API root.
pub(crate) struct CatalogueClient<'a> {
    config: &'a DeezerConfig,
    transport: &'a Transport,
}

impl<'a> CatalogueClient<'a> {
    pub(crate) const fn new(config: &'a DeezerConfig, transport: &'a Transport) -> Self {
        Self { config, transport }
    }

    pub(crate) async fn search(
        &self,
        query: &str,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        let needle = query.trim();
        if needle.is_empty() {
            return Ok(Page::empty());
        }
        let offset = parse_offset(cursor.as_ref(), SEARCH_CURSOR_PREFIX)?;
        let limit = PAGE_SIZE.to_string();
        let index = offset.to_string();
        let url = self.build_url(
            &["search"],
            &[("q", needle), ("limit", &limit), ("index", &index)],
        )?;
        let value = self.get_json(url, "/search", cancel).await?;
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| shape("search.data"))?;
        let items = data
            .iter()
            .map(parse_search_item)
            .collect::<Result<Vec<_>, _>>()?;
        let total = value
            .get("total")
            .and_then(value_i64)
            .and_then(|total| usize::try_from(total).ok());
        let next = next_search_cursor(offset, items.len(), total);
        Ok(Page::new(items, next))
    }

    pub(crate) async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        let id = parse_id(id.as_str(), "artist")?;
        let id_text = id.to_string();
        let url = self.build_url(&["artist", &id_text], &[])?;
        let value = self.get_json(url, "/artist", cancel).await?;
        parse_artist_value(&value)
    }

    pub(crate) async fn album(
        &self,
        id: &AlbumId,
        cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        let id = parse_id(id.as_str(), "album")?;
        let id_text = id.to_string();
        let url = self.build_url(&["album", &id_text], &[])?;
        let value = self.get_json(url, "/album", cancel).await?;
        parse_album_value(&value)
    }

    pub(crate) async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        let id = parse_id(id.as_str(), "track")?;
        let id_text = id.to_string();
        let url = self.build_url(&["track", &id_text], &[])?;
        let value = self.get_json(url, "/track", cancel).await?;
        parse_track_value(&value)
    }

    pub(crate) async fn playlist(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        let id = parse_id(id.as_str(), "playlist")?;
        let id_text = id.to_string();
        let url = self.build_url(&["playlist", &id_text], &[])?;
        let value = self.get_json(url, "/playlist", cancel).await?;
        parse_playlist_value(&value)
    }

    pub(crate) async fn playlist_tracks(
        &self,
        id: &PlaylistId,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        let id = parse_id(id.as_str(), "playlist")?;
        let prefix = format!("{PLAYLIST_TRACKS_CURSOR_PREFIX}{id}:");
        let offset = parse_offset(cursor.as_ref(), &prefix)?;
        let id_text = id.to_string();
        let limit = PAGE_SIZE.to_string();
        let index = offset.to_string();
        let url = self.build_url(
            &["playlist", &id_text, "tracks"],
            &[("limit", &limit), ("index", &index)],
        )?;
        let value = self.get_json(url, "/playlist/tracks", cancel).await?;
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| shape("playlist_tracks.data"))?;
        let items = data
            .iter()
            .map(parse_track_value)
            .collect::<Result<Vec<_>, _>>()?;
        let total = value
            .get("total")
            .and_then(value_i64)
            .and_then(|total| usize::try_from(total).ok());
        let next = next_cursor(offset, items.len(), total, &prefix);
        Ok(Page::new(items, next))
    }

    fn build_url(
        &self,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<reqwest::Url, ProviderError> {
        let configured = self.config.public_api_url().map_err(config_error)?;
        let mut url = configured.clone();
        let mut path = url.path().trim_end_matches('/').to_owned();
        for segment in segments {
            path.push('/');
            path.push_str(segment);
        }
        if path.is_empty() {
            path.push('/');
        }
        url.set_path(&path);
        url.query_pairs_mut().clear();
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        ensure_allowed_url(&url, &configured)?;
        Ok(url)
    }

    async fn get_json(
        &self,
        url: reqwest::Url,
        log_path: &'static str,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        let configured = self.config.public_api_url().map_err(config_error)?;
        ensure_allowed_url(&url, &configured)?;
        let template = HttpRequestTemplate {
            method: Method::GET,
            url,
            headers: vec![(ACCEPT_LANGUAGE, HeaderValue::from_static("en"))],
            body: None,
            log_path,
            idempotent: true,
        };
        let response = self.transport.send(&template, cancel).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(status_error(
                status,
                response.headers(),
                ErrorDomain::Public,
            ));
        }
        let value = read_json_bounded(response, MAX_PUBLIC_RESPONSE_BYTES, cancel).await?;
        if let Some((code, kind)) = envelope_error(&value) {
            return Err(DeezerError::Remote { code, kind }.into_unavailable());
        }
        Ok(value)
    }
}

fn shape(field: &'static str) -> ProviderError {
    DeezerError::Shape { field }.into_invalid()
}

pub(crate) fn parse_id(raw: &str, entity: &'static str) -> Result<i64, ProviderError> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(DeezerError::InvalidIdentifier { entity }.into_invalid());
    }
    let id = raw
        .parse::<i64>()
        .map_err(|_| DeezerError::InvalidIdentifier { entity }.into_invalid())?;
    if id <= 0 {
        return Err(DeezerError::InvalidIdentifier { entity }.into_invalid());
    }
    Ok(id)
}

pub(crate) fn parse_offset(cursor: Option<&Cursor>, prefix: &str) -> Result<usize, ProviderError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let raw = cursor
        .as_str()
        .strip_prefix(prefix)
        .ok_or_else(|| DeezerError::InvalidCursor.into_invalid())?;
    raw.parse::<usize>()
        .map_err(|_| DeezerError::InvalidCursor.into_invalid())
}

fn next_search_cursor(offset: usize, item_count: usize, total: Option<usize>) -> Option<Cursor> {
    next_cursor(offset, item_count, total, SEARCH_CURSOR_PREFIX)
}

fn next_cursor(
    offset: usize,
    item_count: usize,
    total: Option<usize>,
    prefix: &str,
) -> Option<Cursor> {
    if item_count < PAGE_SIZE {
        return None;
    }
    let next = offset.saturating_add(item_count);
    if total.is_some_and(|total| next >= total) {
        return None;
    }
    Some(Cursor::new(format!("{prefix}{next}")))
}

pub(crate) fn paginate_local<T: Clone>(
    items: &[T],
    cursor: Option<&Cursor>,
    prefix: &str,
) -> Result<Page<T>, ProviderError> {
    let offset = parse_offset(cursor, prefix)?;
    let end = offset.saturating_add(PAGE_SIZE).min(items.len());
    let page_items = if offset < items.len() {
        items[offset..end].to_vec()
    } else {
        Vec::new()
    };
    let next = if end < items.len() {
        Some(Cursor::new(format!("{prefix}{end}")))
    } else {
        None
    };
    Ok(Page::new(page_items, next))
}

fn required_id(value: &Value, entity: &'static str) -> Result<i64, ProviderError> {
    value
        .get("id")
        .and_then(value_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| DeezerError::InvalidIdentifier { entity }.into_invalid())
}

fn required_text<'a>(
    value: &'a Value,
    field: &str,
    shape_field: &'static str,
) -> Result<&'a str, ProviderError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| shape(shape_field))
}

fn optional_text(value: &Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn pointer_text(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn duration_ms(value: &Value) -> Option<u64> {
    value
        .get("duration")
        .and_then(value_i64)
        .filter(|seconds| *seconds >= 0)
        .and_then(|seconds| u64::try_from(seconds).ok())
        .map(|seconds| seconds.saturating_mul(1000))
}

fn parse_track_value(value: &Value) -> Result<Track, ProviderError> {
    let id = required_id(value, "track")?;
    let title = required_text(value, "title", "track.title")?;
    let artist = pointer_text(value, "/artist/name").unwrap_or_else(|| "Unknown artist".to_owned());
    let album = pointer_text(value, "/album/title");
    Ok(Track {
        id: TrackId::new(id.to_string()),
        title: title.to_owned(),
        artist,
        album,
        duration_ms: duration_ms(value),
    })
}

fn parse_search_item(value: &Value) -> Result<SearchItem, ProviderError> {
    Ok(SearchItem::Track(parse_track_value(value)?))
}

fn parse_artist_value(value: &Value) -> Result<Artist, ProviderError> {
    let id = required_id(value, "artist")?;
    let name = required_text(value, "name", "artist.name")?;
    Ok(Artist {
        id: ArtistId::new(id.to_string()),
        name: name.to_owned(),
    })
}

fn parse_album_value(value: &Value) -> Result<Album, ProviderError> {
    let id = required_id(value, "album")?;
    let title = required_text(value, "title", "album.title")?;
    let artist = pointer_text(value, "/artist/name").unwrap_or_else(|| "Unknown artist".to_owned());
    let year = value
        .get("release_date")
        .and_then(Value::as_str)
        .and_then(|date| date.get(..4))
        .and_then(|year| year.parse::<u16>().ok())
        .or_else(|| {
            value
                .get("year")
                .and_then(value_i64)
                .and_then(|year| u16::try_from(year).ok())
        });
    let track_count = value
        .get("nb_tracks")
        .and_then(value_i64)
        .and_then(|count| u32::try_from(count).ok());
    Ok(Album {
        id: AlbumId::new(id.to_string()),
        title: title.to_owned(),
        artist,
        year,
        track_count,
    })
}

fn parse_playlist_value(value: &Value) -> Result<Playlist, ProviderError> {
    let id = required_id(value, "playlist")?;
    let title = required_text(value, "title", "playlist.title")?;
    let description = optional_text(value, "description");
    let track_count = value
        .get("nb_tracks")
        .or_else(|| value.get("nb_songs"))
        .and_then(value_i64)
        .and_then(|count| u32::try_from(count).ok());
    Ok(Playlist {
        id: PlaylistId::new(id.to_string()),
        title: title.to_owned(),
        description,
        track_count,
    })
}

pub(crate) fn parse_gateway_playlist(value: &Value) -> Result<Playlist, ProviderError> {
    let id = value
        .get("PLAYLIST_ID")
        .or_else(|| value.get("id"))
        .and_then(value_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| DeezerError::InvalidIdentifier { entity: "playlist" }.into_invalid())?;
    let title = value
        .get("TITLE")
        .or_else(|| value.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or_else(|| shape("playlist.title"))?;
    let description = value
        .get("DESCRIPTION")
        .or_else(|| value.get("description"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    let track_count = value
        .get("NB_SONGS")
        .or_else(|| value.get("NB_TRACKS"))
        .or_else(|| value.get("nb_tracks"))
        .and_then(value_i64)
        .and_then(|count| u32::try_from(count).ok());
    Ok(Playlist {
        id: PlaylistId::new(id.to_string()),
        title: title.to_owned(),
        description,
        track_count,
    })
}

pub(crate) fn parse_gateway_track(value: &Value) -> Result<Track, ProviderError> {
    let id = value
        .get("SNG_ID")
        .or_else(|| value.get("id"))
        .and_then(value_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| DeezerError::InvalidIdentifier { entity: "track" }.into_invalid())?;
    let title = value
        .get("SNG_TITLE")
        .or_else(|| value.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map_or_else(|| format!("Deezer track {id}"), str::to_owned);
    let artist = value
        .get("ART_NAME")
        .or_else(|| value.get("artist"))
        .and_then(|artist| {
            artist.as_str().map(str::to_owned).or_else(|| {
                artist
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
        })
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Unknown artist".to_owned());
    let album = value
        .get("ALB_TITLE")
        .or_else(|| value.get("album"))
        .and_then(|album| {
            album.as_str().map(str::to_owned).or_else(|| {
                album
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
        })
        .map(|title| title.trim().to_owned())
        .filter(|title| !title.is_empty());
    let duration_ms = value
        .get("DURATION")
        .or_else(|| value.get("duration"))
        .and_then(value_i64)
        .filter(|seconds| *seconds >= 0)
        .and_then(|seconds| u64::try_from(seconds).ok())
        .map(|seconds| seconds.saturating_mul(1000));
    Ok(Track {
        id: TrackId::new(id.to_string()),
        title,
        artist,
        album,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_entity_parsers_extract_required_fields() {
        let track = parse_track_value(&json!({
            "id": 3_135_556,
            "title": "Synthetic Track",
            "artist": {"name": "Synthetic Artist"},
            "album": {"title": "Synthetic Album"},
            "duration": 245
        }))
        .expect("track");
        assert_eq!(track.id.as_str(), "3135556");
        assert_eq!(track.title, "Synthetic Track");
        assert_eq!(track.artist, "Synthetic Artist");
        assert_eq!(track.album.as_deref(), Some("Synthetic Album"));
        assert_eq!(track.duration_ms, Some(245_000));
        let album = parse_album_value(&json!({
            "id": 7,
            "title": "Album",
            "artist": {"name": "Artist"},
            "release_date": "2024-05-01",
            "nb_tracks": 10
        }))
        .expect("album");
        assert_eq!(album.year, Some(2024));
        assert_eq!(album.track_count, Some(10));
        let artist = parse_artist_value(&json!({"id": 8, "name": "Artist"})).expect("artist");
        assert_eq!(artist.id.as_str(), "8");
        let playlist = parse_playlist_value(&json!({
            "id": 9,
            "title": "Playlist",
            "description": "Synthetic",
            "nb_tracks": 3
        }))
        .expect("playlist");
        assert_eq!(playlist.description.as_deref(), Some("Synthetic"));
        assert_eq!(playlist.track_count, Some(3));
    }

    #[test]
    fn gateway_shapes_parse_without_panicking_on_missing_fields() {
        let track = parse_gateway_track(&json!({
            "SNG_ID": "42",
            "SNG_TITLE": "Song",
            "ART_NAME": "Singer",
            "ALB_TITLE": "Record",
            "DURATION": 12
        }))
        .expect("gateway track");
        assert_eq!(track.id.as_str(), "42");
        assert_eq!(track.album.as_deref(), Some("Record"));
        assert_eq!(track.duration_ms, Some(12_000));
        let playlist = parse_gateway_playlist(&json!({
            "PLAYLIST_ID": 5,
            "TITLE": "List",
            "NB_SONGS": 2
        }))
        .expect("gateway playlist");
        assert_eq!(playlist.track_count, Some(2));
        assert!(parse_gateway_track(&json!({"SNG_TITLE": "No id"})).is_err());
        assert!(parse_gateway_playlist(&json!({"TITLE": "No id"})).is_err());
    }

    #[test]
    fn cursors_are_provider_scoped_and_paginate_locally() {
        let items: Vec<u32> = (0..30).collect();
        let first = paginate_local(&items, None, "deezer:playlists:").expect("first");
        assert_eq!(first.items.len(), PAGE_SIZE);
        assert_eq!(
            first.next.as_ref().map(Cursor::as_str),
            Some("deezer:playlists:25")
        );
        let second =
            paginate_local(&items, first.next.as_ref(), "deezer:playlists:").expect("second");
        assert_eq!(second.items, vec![25, 26, 27, 28, 29]);
        assert!(second.next.is_none());
        assert!(
            paginate_local(
                &[1, 2, 3],
                Some(&Cursor::new("foreign:0")),
                "deezer:playlists:"
            )
            .is_err()
        );
    }

    #[test]
    fn invalid_identifiers_are_rejected() {
        for bad in ["", "0", "-1", "1a", " 1"] {
            assert!(parse_id(bad, "track").is_err(), "bad id={bad}");
        }
        assert_eq!(parse_id("3135556", "track").expect("valid id"), 3_135_556);
    }
}
