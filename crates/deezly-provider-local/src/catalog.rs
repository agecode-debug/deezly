//! Catalogue derivation (tracks, albums, artists), search and pagination.

use std::io::{Error as IoError, ErrorKind};

use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId};
use deezly_domain::model::{Album, Artist, SearchItem};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::store::IndexedTrack;

use crate::{CURSOR_PREFIX, PAGE_SIZE, sha256_hex};

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) struct Catalog {
    pub(super) tracks: Vec<IndexedTrack>,
    pub(super) albums: Vec<Album>,
    pub(super) artists: Vec<Artist>,
}

impl Catalog {
    pub(super) fn search_items(&self, needle: &str) -> Vec<SearchItem> {
        let mut items = Vec::new();
        for track in &self.tracks {
            let matches = track.title.to_lowercase().contains(needle)
                || track.artist.to_lowercase().contains(needle)
                || track
                    .album
                    .as_deref()
                    .is_some_and(|album| album.to_lowercase().contains(needle));
            if matches {
                items.push(SearchItem::Track(track.to_track()));
            }
        }
        for album in &self.albums {
            if album.title.to_lowercase().contains(needle)
                || album.artist.to_lowercase().contains(needle)
            {
                items.push(SearchItem::Album(album.clone()));
            }
        }
        for artist in &self.artists {
            if artist.name.to_lowercase().contains(needle) {
                items.push(SearchItem::Artist(artist.clone()));
            }
        }
        items
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) fn build_catalog(tracks: Vec<IndexedTrack>) -> Catalog {
    let mut albums: Vec<Album> = Vec::new();
    let mut artists: Vec<Artist> = Vec::new();
    let mut artist_keys: Vec<String> = Vec::new();
    for track in &tracks {
        let artist_key = track.artist.to_lowercase();
        if !artist_keys.contains(&artist_key) {
            artist_keys.push(artist_key.clone());
            artists.push(Artist {
                id: artist_id(&artist_key),
                name: track.artist.clone(),
            });
        }
        let Some(album_title) = track.album.as_deref() else {
            continue;
        };
        let album_key = format!("{}\0{}", album_title.to_lowercase(), artist_key);
        let id = album_id(&album_key);
        if let Some(existing) = albums.iter_mut().find(|album| album.id == id) {
            existing.track_count = Some(
                existing
                    .track_count
                    .map_or(1, |count| count.saturating_add(1)),
            );
            if existing.year.is_none() {
                existing.year = track.year;
            }
        } else {
            albums.push(Album {
                id,
                title: album_title.to_owned(),
                artist: track.artist.clone(),
                year: track.year,
                track_count: Some(1),
            });
        }
    }
    Catalog {
        tracks,
        albums,
        artists,
    }
}

fn album_id(key: &str) -> AlbumId {
    AlbumId::new(format!("local-album-{}", &sha256_hex(key.as_bytes())[..32]))
}

fn artist_id(key: &str) -> ArtistId {
    ArtistId::new(format!(
        "local-artist-{}",
        &sha256_hex(key.as_bytes())[..32]
    ))
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) fn paginate<T: Clone>(
    items: &[T],
    cursor: Option<Cursor>,
) -> Result<Page<T>, ProviderError> {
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
