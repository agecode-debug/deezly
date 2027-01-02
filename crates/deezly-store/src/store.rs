//! SQLite store: schema v1, playlist CRUD, queue snapshot, and quarantine.

use std::fmt;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deezly_domain::ids::{PlaylistId, TrackId};
use deezly_domain::model::Playlist;
use deezly_domain::playlist::{self, PlaylistRuleError};
use deezly_domain::snapshot::QueueSnapshot;
use deezly_domain::store::{
    CacheEntityKind, CacheEntry, CacheFreshness, CachePolicy, CachePurgeResult, CacheStats,
    CachedMetadata, IndexedTrack, LibraryFolder, LibraryIndex, LocalFavouritesStore,
    LocalPlaylistStore, MetadataCache, QueueSnapshotStore, SettingsStore, StoreError,
};
use directories::BaseDirs;
use rusqlite::{Connection, ErrorCode, Transaction, params};
use uuid::Uuid;

use crate::actor::{Actor, CallFuture};
use crate::migrations::{MIGRATIONS, Migration, SCHEMA_VERSION};

/// Application directory name inside the platform Application Support folder.
pub const APP_DIR_NAME: &str = "app.deezly.music";

/// Database file name inside [`APP_DIR_NAME`].
pub const DATABASE_FILE_NAME: &str = "deezly.db";

const BUSY_TIMEOUT_MS: u64 = 5000;
const CACHE_POLICY: CachePolicy = CachePolicy::standard();

/// Report of a quarantined corrupt database file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quarantine {
    /// New path of the quarantined database file.
    pub path: PathBuf,
    /// Side files (`-wal`, `-shm`) that could not be renamed, if any.
    pub side_file_failures: Vec<String>,
}

/// Result of opening the store.
#[derive(Debug)]
pub struct OpenedStore {
    /// Ready-to-use store handle.
    pub store: SqliteStore,
    /// Quarantine report when a corrupt database was moved aside.
    pub quarantined: Option<Quarantine>,
}

/// Handle to the SQLite store actor.
///
/// Cloning the handle keeps the same worker thread and connection. Dropping the
/// last handle closes the queue and joins the worker thread.
#[derive(Clone)]
pub struct SqliteStore {
    actor: Arc<Actor>,
}

impl fmt::Debug for SqliteStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SqliteStore")
            .finish_non_exhaustive()
    }
}

impl SqliteStore {
    /// Opens or creates the store file at `path`.
    ///
    /// A corrupt or non-database file is quarantined and a fresh database is
    /// created at `path`. A database with a newer schema version is refused
    /// without touching the file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedStore, StoreError> {
        open_file(path.as_ref())
    }

    /// Opens a fresh in-memory store (tests only; not persisted).
    pub fn open_in_memory() -> Result<OpenedStore, StoreError> {
        let mut connection = Connection::open_in_memory().map_err(StoreError::backend)?;
        prepare_connection(&mut connection, false).map_err(OpenFailure::into_store_error)?;
        Ok(OpenedStore {
            store: Self::spawn(connection)?,
            quarantined: None,
        })
    }

    /// Opens or creates the store in the platform data directory.
    pub fn open_default() -> Result<OpenedStore, StoreError> {
        let directory = default_data_dir()?;
        if !directory.exists() {
            fs::create_dir_all(&directory).map_err(StoreError::backend)?;
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
                .map_err(StoreError::backend)?;
        }
        Self::open(directory.join(DATABASE_FILE_NAME))
    }

    /// Returns the default database path without creating anything.
    pub fn default_database_path() -> Result<PathBuf, StoreError> {
        Ok(default_data_dir()?.join(DATABASE_FILE_NAME))
    }

    fn spawn(connection: Connection) -> Result<Self, StoreError> {
        Ok(Self {
            actor: Arc::new(Actor::spawn(connection)?),
        })
    }

    fn submit<T, F>(&self, job: F) -> CallFuture<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        self.actor.submit(job)
    }
}

#[cfg(test)]
impl SqliteStore {
    pub(crate) async fn with_connection<T, F>(&self, job: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        self.submit(job).await
    }
}

#[async_trait]
impl LocalPlaylistStore for SqliteStore {
    async fn list_playlists(&self) -> Result<Vec<Playlist>, StoreError> {
        self.submit(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT p.id, p.name, \
                     (SELECT COUNT(*) FROM local_playlist_tracks t WHERE t.playlist_id = p.id) \
                     FROM local_playlists p ORDER BY p.created_at ASC, p.rowid ASC",
                )
                .map_err(StoreError::backend)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })
                .map_err(StoreError::backend)?;
            let mut playlists = Vec::new();
            for row in rows {
                let (id, name, count) = row.map_err(StoreError::backend)?;
                playlists.push(Playlist {
                    id: PlaylistId::new(id),
                    title: name,
                    description: None,
                    track_count: Some(track_count_from_i64(count)?),
                });
            }
            Ok(playlists)
        })
        .await
    }

    async fn create_playlist(&self, title: &str) -> Result<Playlist, StoreError> {
        let title = playlist::validate_title(title)?;
        let id = PlaylistId::new(Uuid::new_v4().to_string());
        let created_id = id.clone();
        let created_title = title.clone();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let now = now_unix_seconds_i64();
            transaction
                .execute(
                    "INSERT INTO local_playlists (id, name, created_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?4)",
                    params![created_id.as_str(), created_title.as_str(), now, now],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(Playlist {
                id: created_id,
                title: created_title,
                description: None,
                track_count: Some(0),
            })
        })
        .await
    }

    async fn rename_playlist(&self, id: &PlaylistId, title: &str) -> Result<Playlist, StoreError> {
        let title = playlist::validate_title(title)?;
        let id = id.clone();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let now = now_unix_seconds_i64();
            let updated = transaction
                .execute(
                    "UPDATE local_playlists SET name = ?1, updated_at = ?2 WHERE id = ?3",
                    params![title.as_str(), now, id.as_str()],
                )
                .map_err(StoreError::backend)?;
            if updated == 0 {
                return Err(StoreError::NotFound(format!("playlist {id}")));
            }
            let count: i64 = transaction
                .query_row(
                    "SELECT COUNT(*) FROM local_playlist_tracks WHERE playlist_id = ?1",
                    params![id.as_str()],
                    |row| row.get(0),
                )
                .map_err(StoreError::backend)?;
            let track_count = track_count_from_i64(count)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(Playlist {
                id,
                title,
                description: None,
                track_count: Some(track_count),
            })
        })
        .await
    }

    async fn delete_playlist(&self, id: &PlaylistId) -> Result<(), StoreError> {
        let id = id.clone();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let deleted = transaction
                .execute(
                    "DELETE FROM local_playlists WHERE id = ?1",
                    params![id.as_str()],
                )
                .map_err(StoreError::backend)?;
            if deleted == 0 {
                return Err(StoreError::NotFound(format!("playlist {id}")));
            }
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn playlist_track_ids(&self, id: &PlaylistId) -> Result<Vec<TrackId>, StoreError> {
        let id = id.clone();
        self.submit(move |connection| {
            ensure_playlist_exists(connection, &id)?;
            load_track_ids(connection, &id)
        })
        .await
    }

    async fn add_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), StoreError> {
        let playlist_id = playlist_id.clone();
        let track_id = track_id.clone();
        self.submit(move |connection| {
            mutate_tracks(connection, &playlist_id, |tracks| {
                playlist::add_track(tracks, track_id)
            })
        })
        .await
    }

    async fn remove_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), StoreError> {
        let playlist_id = playlist_id.clone();
        let track_id = track_id.clone();
        self.submit(move |connection| {
            mutate_tracks(connection, &playlist_id, |tracks| {
                playlist::remove_track(tracks, &track_id)
            })
        })
        .await
    }

    async fn reorder_track(
        &self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
        new_index: usize,
    ) -> Result<(), StoreError> {
        let playlist_id = playlist_id.clone();
        let track_id = track_id.clone();
        self.submit(move |connection| {
            mutate_tracks(connection, &playlist_id, |tracks| {
                playlist::reorder_track(tracks, &track_id, new_index)
            })
        })
        .await
    }
}

#[async_trait]
impl QueueSnapshotStore for SqliteStore {
    async fn load_queue_snapshot(&self) -> Result<Option<QueueSnapshot>, StoreError> {
        self.submit(|connection| {
            let document = match connection.query_row(
                "SELECT document FROM queue_snapshot WHERE id = 1",
                [],
                |row| row.get::<_, String>(0),
            ) {
                Ok(document) => document,
                Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
                Err(error) => return Err(StoreError::backend(error)),
            };
            let parsed = serde_json::from_str::<QueueSnapshot>(&document);
            let snapshot = match parsed {
                Ok(snapshot) if snapshot.validate().is_ok() => snapshot,
                _ => {
                    // Unreadable document: discard this row alone, keep the rest.
                    let transaction = connection.transaction().map_err(StoreError::backend)?;
                    transaction
                        .execute("DELETE FROM queue_snapshot WHERE id = 1", [])
                        .map_err(StoreError::backend)?;
                    transaction.commit().map_err(StoreError::backend)?;
                    return Ok(None);
                }
            };
            Ok(Some(snapshot))
        })
        .await
    }

    async fn save_queue_snapshot(&self, snapshot: &QueueSnapshot) -> Result<(), StoreError> {
        snapshot.validate()?;
        let document = serde_json::to_string(snapshot).map_err(StoreError::backend)?;
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            transaction
                .execute(
                    "INSERT INTO queue_snapshot (id, document, updated_at) VALUES (1, ?1, ?2) \
                     ON CONFLICT(id) DO UPDATE SET \
                     document = excluded.document, updated_at = excluded.updated_at",
                    params![document, now_unix_seconds_i64()],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn clear_queue_snapshot(&self) -> Result<(), StoreError> {
        self.submit(|connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            transaction
                .execute("DELETE FROM queue_snapshot WHERE id = 1", [])
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }
}

#[async_trait]
impl LibraryIndex for SqliteStore {
    async fn list_folders(&self) -> Result<Vec<LibraryFolder>, StoreError> {
        self.submit(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT id, bookmark, display_path, added_at FROM library_folders \
                     ORDER BY added_at ASC, rowid ASC",
                )
                .map_err(StoreError::backend)?;
            let rows = statement
                .query_map([], |row| {
                    Ok(LibraryFolder {
                        id: row.get(0)?,
                        bookmark: row.get(1)?,
                        display_path: row.get(2)?,
                        added_at: row.get(3)?,
                    })
                })
                .map_err(StoreError::backend)?;
            let mut folders = Vec::new();
            for row in rows {
                folders.push(row.map_err(StoreError::backend)?);
            }
            Ok(folders)
        })
        .await
    }

    async fn upsert_folder(&self, folder: &LibraryFolder) -> Result<(), StoreError> {
        if folder.id.trim().is_empty() {
            return Err(StoreError::InvalidData(
                "library folder id is empty".to_owned(),
            ));
        }
        let id = folder.id.clone();
        let bookmark = folder.bookmark.clone();
        let display_path = folder.display_path.clone();
        let added_at = folder.added_at;
        self.submit(move |connection| {
            connection
                .execute(
                    "INSERT INTO library_folders (id, bookmark, display_path, added_at) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT(id) DO UPDATE SET \
                     bookmark = excluded.bookmark, display_path = excluded.display_path",
                    params![id, bookmark, display_path, added_at],
                )
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn remove_folder(&self, folder_id: &str) -> Result<(), StoreError> {
        let folder_id = folder_id.to_owned();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let deleted = transaction
                .execute(
                    "DELETE FROM library_folders WHERE id = ?1",
                    params![folder_id],
                )
                .map_err(StoreError::backend)?;
            if deleted == 0 {
                return Err(StoreError::NotFound(format!("library folder {folder_id}")));
            }
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn replace_folder_tracks(
        &self,
        folder_id: &str,
        tracks: &[IndexedTrack],
    ) -> Result<(), StoreError> {
        let folder_id = folder_id.to_owned();
        let tracks = tracks.to_vec();
        self.submit(move |connection| {
            for track in &tracks {
                if track.folder_id != folder_id {
                    return Err(StoreError::InvalidData(format!(
                        "track {} does not belong to folder {folder_id}",
                        track.id
                    )));
                }
                validate_relative_path(&track.relative_path)?;
            }
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            ensure_folder_exists(&transaction, &folder_id)?;
            transaction
                .execute(
                    "DELETE FROM library_tracks WHERE folder_id = ?1",
                    params![folder_id],
                )
                .map_err(StoreError::backend)?;
            {
                let mut insert = transaction
                    .prepare(
                        "INSERT INTO library_tracks (id, folder_id, relative_path, title, \
                         artist, album, track_number, disc_number, year, genre, duration_ms, \
                         codec, sample_rate_hz, bit_depth, channels, file_size, modified_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, \
                         ?14, ?15, ?16, ?17)",
                    )
                    .map_err(StoreError::backend)?;
                for track in &tracks {
                    insert
                        .execute(params![
                            track.id.as_str(),
                            track.folder_id.as_str(),
                            track.relative_path.as_str(),
                            track.title.as_str(),
                            track.artist.as_str(),
                            track.album.as_deref(),
                            optional_u32_to_i64(track.track_number),
                            optional_u32_to_i64(track.disc_number),
                            track.year.map(i64::from),
                            track.genre.as_deref(),
                            optional_u64_to_i64(track.duration_ms)?,
                            track.codec.as_str(),
                            optional_u32_to_i64(track.sample_rate_hz),
                            track.bit_depth.map(i64::from),
                            track.channels.map(i64::from),
                            u64_to_i64(track.file_size)?,
                            track.modified_at,
                        ])
                        .map_err(StoreError::backend)?;
                }
            }
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn list_tracks(&self) -> Result<Vec<IndexedTrack>, StoreError> {
        self.submit(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT id, folder_id, relative_path, title, artist, album, track_number, \
                     disc_number, year, genre, duration_ms, codec, sample_rate_hz, bit_depth, \
                     channels, file_size, modified_at FROM library_tracks \
                     ORDER BY folder_id ASC, relative_path ASC, id ASC",
                )
                .map_err(StoreError::backend)?;
            let rows = statement
                .query_map([], |row| {
                    Ok(RawIndexedTrack {
                        id: row.get(0)?,
                        folder_id: row.get(1)?,
                        relative_path: row.get(2)?,
                        title: row.get(3)?,
                        artist: row.get(4)?,
                        album: row.get(5)?,
                        track_number: row.get(6)?,
                        disc_number: row.get(7)?,
                        year: row.get(8)?,
                        genre: row.get(9)?,
                        duration_ms: row.get(10)?,
                        codec: row.get(11)?,
                        sample_rate_hz: row.get(12)?,
                        bit_depth: row.get(13)?,
                        channels: row.get(14)?,
                        file_size: row.get(15)?,
                        modified_at: row.get(16)?,
                    })
                })
                .map_err(StoreError::backend)?;
            let mut tracks = Vec::new();
            for row in rows {
                let raw = row.map_err(StoreError::backend)?;
                tracks.push(raw.into_indexed()?);
            }
            Ok(tracks)
        })
        .await
    }
}

#[async_trait]
impl LocalFavouritesStore for SqliteStore {
    async fn list_local_favourites(&self) -> Result<Vec<TrackId>, StoreError> {
        self.submit(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT track_id FROM local_favourites \
                     ORDER BY added_at ASC, rowid ASC",
                )
                .map_err(StoreError::backend)?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(StoreError::backend)?;
            let mut favourites = Vec::new();
            for row in rows {
                favourites.push(TrackId::new(row.map_err(StoreError::backend)?));
            }
            Ok(favourites)
        })
        .await
    }

    async fn set_local_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
    ) -> Result<(), StoreError> {
        let track_id = track_id.clone();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            if favourite {
                transaction
                    .execute(
                        "INSERT INTO local_favourites (track_id, added_at) VALUES (?1, ?2) \
                         ON CONFLICT(track_id) DO NOTHING",
                        params![track_id.as_str(), now_unix_seconds_i64()],
                    )
                    .map_err(StoreError::backend)?;
            } else {
                transaction
                    .execute(
                        "DELETE FROM local_favourites WHERE track_id = ?1",
                        params![track_id.as_str()],
                    )
                    .map_err(StoreError::backend)?;
            }
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn is_local_favourite(&self, track_id: &TrackId) -> Result<bool, StoreError> {
        let track_id = track_id.clone();
        self.submit(move |connection| {
            let exists: i64 = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_favourites WHERE track_id = ?1)",
                    params![track_id.as_str()],
                    |row| row.get(0),
                )
                .map_err(StoreError::backend)?;
            Ok(exists != 0)
        })
        .await
    }
}

#[async_trait]
impl SettingsStore for SqliteStore {
    async fn get_setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        validate_setting_key(key)?;
        let key = key.to_owned();
        self.submit(move |connection| {
            match connection.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            ) {
                Ok(value) => Ok(Some(value)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(error) => Err(StoreError::backend(error)),
            }
        })
        .await
    }

    async fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        validate_setting_key(key)?;
        let key = key.to_owned();
        let value = value.to_owned();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            transaction
                .execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2) \
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(())
        })
        .await
    }

    async fn remove_setting(&self, key: &str) -> Result<bool, StoreError> {
        validate_setting_key(key)?;
        let key = key.to_owned();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let deleted = transaction
                .execute("DELETE FROM settings WHERE key = ?1", params![key])
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(deleted > 0)
        })
        .await
    }
}

#[async_trait]
impl MetadataCache for SqliteStore {
    async fn get_metadata(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
        now_unix_seconds: i64,
    ) -> Result<Option<CachedMetadata>, StoreError> {
        validate_cache_key(provider_id, entity_id)?;
        let provider_id = provider_id.to_owned();
        let entity_id = entity_id.to_owned();
        let policy = CACHE_POLICY;
        self.submit(move |connection| {
            let row = connection.query_row(
                "SELECT payload_json, size_bytes, fetched_at, last_used_at \
                 FROM metadata_cache \
                 WHERE provider_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
                params![provider_id, kind.as_str(), entity_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            );
            let (payload_json, size_bytes, fetched_at, last_used_at) = match row {
                Ok(values) => values,
                Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
                Err(error) => return Err(StoreError::backend(error)),
            };
            let size_matches =
                u64::try_from(size_bytes).ok() == u64::try_from(payload_json.len()).ok();
            let payload_valid = validate_cache_payload(&payload_json).is_ok();
            let too_large = payload_json.len() > policy.max_entry_bytes;
            let expired = policy.freshness(fetched_at, now_unix_seconds) == CacheFreshness::Expired;
            if !size_matches || !payload_valid || too_large || expired {
                let transaction = connection.transaction().map_err(StoreError::backend)?;
                transaction
                    .execute(
                        "DELETE FROM metadata_cache \
                         WHERE provider_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
                        params![provider_id, kind.as_str(), entity_id],
                    )
                    .map_err(StoreError::backend)?;
                transaction.commit().map_err(StoreError::backend)?;
                return Ok(None);
            }
            let size_bytes = u64::try_from(size_bytes).unwrap_or(0);
            let new_last_used = last_used_at.max(now_unix_seconds);
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            transaction
                .execute(
                    "UPDATE metadata_cache SET last_used_at = ?4 \
                     WHERE provider_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
                    params![provider_id, kind.as_str(), entity_id, new_last_used],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(Some(CachedMetadata {
                provider_id,
                kind,
                entity_id,
                payload_json,
                size_bytes,
                fetched_at,
                last_used_at: new_last_used,
            }))
        })
        .await
    }

    async fn put_metadata(&self, entry: &CacheEntry) -> Result<bool, StoreError> {
        validate_cache_key(&entry.provider_id, &entry.entity_id)?;
        validate_cache_payload(&entry.payload_json)?;
        let policy = CACHE_POLICY;
        if entry.payload_json.len() > policy.max_entry_bytes
            || entry.payload_json.len() > policy.max_total_bytes
        {
            return Ok(false);
        }
        let size_i64 = i64::try_from(entry.payload_json.len()).map_err(|_| {
            StoreError::InvalidData("cache entry size exceeds the supported range".to_owned())
        })?;
        let provider_id = entry.provider_id.clone();
        let kind = entry.kind;
        let entity_id = entry.entity_id.clone();
        let payload_json = entry.payload_json.clone();
        let fetched_at = entry.fetched_at;
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            transaction
                .execute(
                    "INSERT INTO metadata_cache \
                     (provider_id, entity_kind, entity_id, payload_json, size_bytes, \
                      fetched_at, last_used_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                     ON CONFLICT(provider_id, entity_kind, entity_id) DO UPDATE SET \
                     payload_json = excluded.payload_json, \
                     size_bytes = excluded.size_bytes, \
                     fetched_at = excluded.fetched_at, \
                     last_used_at = excluded.last_used_at",
                    params![
                        provider_id,
                        kind.as_str(),
                        entity_id,
                        payload_json,
                        size_i64,
                        fetched_at,
                        fetched_at
                    ],
                )
                .map_err(StoreError::backend)?;
            let cap = i64::try_from(policy.max_total_bytes).unwrap_or(i64::MAX);
            let mut total: i64 = transaction
                .query_row(
                    "SELECT COALESCE(SUM(size_bytes), 0) FROM metadata_cache",
                    [],
                    |row| row.get(0),
                )
                .map_err(StoreError::backend)?;
            while total > cap {
                let victim = match transaction.query_row(
                    "SELECT rowid, size_bytes FROM metadata_cache \
                     WHERE NOT (provider_id = ?1 AND entity_kind = ?2 AND entity_id = ?3) \
                     ORDER BY last_used_at ASC, fetched_at ASC, \
                     provider_id ASC, entity_kind ASC, entity_id ASC LIMIT 1",
                    params![provider_id, kind.as_str(), entity_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                ) {
                    Ok(victim) => Some(victim),
                    Err(rusqlite::Error::QueryReturnedNoRows) => None,
                    Err(error) => return Err(StoreError::backend(error)),
                };
                let Some((rowid, victim_size)) = victim else {
                    break;
                };
                transaction
                    .execute(
                        "DELETE FROM metadata_cache WHERE rowid = ?1",
                        params![rowid],
                    )
                    .map_err(StoreError::backend)?;
                total = total.saturating_sub(victim_size);
            }
            transaction.commit().map_err(StoreError::backend)?;
            vacuum_after_commit(connection, &policy);
            Ok(true)
        })
        .await
    }

    async fn delete_metadata(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
    ) -> Result<bool, StoreError> {
        validate_cache_key(provider_id, entity_id)?;
        let provider_id = provider_id.to_owned();
        let entity_id = entity_id.to_owned();
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let deleted = transaction
                .execute(
                    "DELETE FROM metadata_cache \
                     WHERE provider_id = ?1 AND entity_kind = ?2 AND entity_id = ?3",
                    params![provider_id, kind.as_str(), entity_id],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            Ok(deleted > 0)
        })
        .await
    }

    async fn cleanup_expired(&self, now_unix_seconds: i64) -> Result<CachePurgeResult, StoreError> {
        let policy = CACHE_POLICY;
        let cutoff = cache_stale_cutoff(now_unix_seconds, &policy);
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let (removed, bytes): (i64, i64) = transaction
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) \
                     FROM metadata_cache WHERE fetched_at < ?1",
                    params![cutoff],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(StoreError::backend)?;
            transaction
                .execute(
                    "DELETE FROM metadata_cache WHERE fetched_at < ?1",
                    params![cutoff],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            vacuum_after_commit(connection, &policy);
            Ok(CachePurgeResult {
                removed_entries: u64::try_from(removed).unwrap_or(0),
                reclaimed_bytes: u64::try_from(bytes).unwrap_or(0),
            })
        })
        .await
    }

    async fn cache_stats(&self) -> Result<CacheStats, StoreError> {
        self.submit(|connection| {
            let (entries, total_bytes): (i64, i64) = connection
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM metadata_cache",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(StoreError::backend)?;
            Ok(CacheStats {
                entries: u64::try_from(entries).unwrap_or(0),
                total_bytes: u64::try_from(total_bytes).unwrap_or(0),
            })
        })
        .await
    }

    async fn purge_provider_cache(
        &self,
        provider_id: &str,
    ) -> Result<CachePurgeResult, StoreError> {
        validate_provider_id(provider_id)?;
        let provider_id = provider_id.to_owned();
        let policy = CACHE_POLICY;
        self.submit(move |connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let (removed, bytes): (i64, i64) = transaction
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) \
                     FROM metadata_cache WHERE provider_id = ?1",
                    params![provider_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(StoreError::backend)?;
            transaction
                .execute(
                    "DELETE FROM metadata_cache WHERE provider_id = ?1",
                    params![provider_id],
                )
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            vacuum_after_commit(connection, &policy);
            Ok(CachePurgeResult {
                removed_entries: u64::try_from(removed).unwrap_or(0),
                reclaimed_bytes: u64::try_from(bytes).unwrap_or(0),
            })
        })
        .await
    }

    async fn purge_all_cache(&self) -> Result<CachePurgeResult, StoreError> {
        self.submit(|connection| {
            let transaction = connection.transaction().map_err(StoreError::backend)?;
            let (removed, bytes): (i64, i64) = transaction
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM metadata_cache",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(StoreError::backend)?;
            transaction
                .execute("DELETE FROM metadata_cache", [])
                .map_err(StoreError::backend)?;
            transaction.commit().map_err(StoreError::backend)?;
            full_vacuum_after_commit(connection);
            Ok(CachePurgeResult {
                removed_entries: u64::try_from(removed).unwrap_or(0),
                reclaimed_bytes: u64::try_from(bytes).unwrap_or(0),
            })
        })
        .await
    }
}

enum OpenFailure {
    Corrupt,
    NewerSchema { found: u32, supported: u32 },
    Other(StoreError),
}

impl OpenFailure {
    fn into_store_error(self) -> StoreError {
        match self {
            Self::Corrupt => StoreError::Corrupt("store file is corrupt".to_owned()),
            Self::NewerSchema { found, supported } => StoreError::NewerSchema { found, supported },
            Self::Other(error) => error,
        }
    }
}

fn open_file(path: &Path) -> Result<OpenedStore, StoreError> {
    let mut connection = match Connection::open(path) {
        Ok(connection) => connection,
        Err(error) if is_corruption(&error) => {
            let quarantine = quarantine_database(path, now_unix_seconds())?;
            let fresh = fresh_file_connection(path)?;
            return Ok(OpenedStore {
                store: SqliteStore::spawn(fresh)?,
                quarantined: Some(quarantine),
            });
        }
        Err(error) => return Err(StoreError::backend(error)),
    };
    match prepare_connection(&mut connection, true) {
        Ok(()) => {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .map_err(StoreError::backend)?;
            Ok(OpenedStore {
                store: SqliteStore::spawn(connection)?,
                quarantined: None,
            })
        }
        Err(OpenFailure::Corrupt) => {
            // Quarantine while the failed connection still holds its file
            // handles so that SQLite cannot remove the stale side files first.
            let quarantine = quarantine_database(path, now_unix_seconds())?;
            drop(connection);
            let fresh = fresh_file_connection(path)?;
            Ok(OpenedStore {
                store: SqliteStore::spawn(fresh)?,
                quarantined: Some(quarantine),
            })
        }
        Err(failure) => Err(failure.into_store_error()),
    }
}

fn fresh_file_connection(path: &Path) -> Result<Connection, StoreError> {
    let mut connection = Connection::open(path).map_err(StoreError::backend)?;
    prepare_connection(&mut connection, true).map_err(OpenFailure::into_store_error)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(StoreError::backend)?;
    Ok(connection)
}

fn prepare_connection(connection: &mut Connection, is_file: bool) -> Result<(), OpenFailure> {
    check_quick_check(connection)?;
    let found = read_user_version(connection)?;
    if found > SCHEMA_VERSION {
        return Err(OpenFailure::NewerSchema {
            found,
            supported: SCHEMA_VERSION,
        });
    }
    apply_pragmas(connection, is_file)?;
    apply_migrations(connection, found)?;
    ensure_incremental_vacuum(connection)
}

fn ensure_incremental_vacuum(connection: &Connection) -> Result<(), OpenFailure> {
    let mode: i64 = connection
        .pragma_query_value(None, "auto_vacuum", |row| row.get(0))
        .map_err(classify_sqlite_error)?;
    if mode == 2 {
        return Ok(());
    }
    connection
        .pragma_update(None, "auto_vacuum", "INCREMENTAL")
        .map_err(classify_sqlite_error)?;
    connection
        .execute_batch("VACUUM")
        .map_err(classify_sqlite_error)?;
    Ok(())
}

fn check_quick_check(connection: &Connection) -> Result<(), OpenFailure> {
    let mut statement = connection
        .prepare("PRAGMA quick_check")
        .map_err(classify_sqlite_error)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(classify_sqlite_error)?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row.map_err(classify_sqlite_error)?);
    }
    if messages.len() == 1 && messages.first().is_some_and(|message| message == "ok") {
        Ok(())
    } else {
        Err(OpenFailure::Corrupt)
    }
}

fn read_user_version(connection: &Connection) -> Result<u32, OpenFailure> {
    let raw: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(classify_sqlite_error)?;
    u32::try_from(raw).map_err(|_| OpenFailure::Corrupt)
}

fn apply_pragmas(connection: &Connection, is_file: bool) -> Result<(), OpenFailure> {
    if is_file {
        let mode: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(classify_sqlite_error)?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(OpenFailure::Other(StoreError::Environment(format!(
                "could not enable WAL journal mode (got {mode})"
            ))));
        }
    }
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(classify_sqlite_error)?;
    connection
        .pragma_update(None, "synchronous", "NORMAL")
        .map_err(classify_sqlite_error)?;
    connection
        .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
        .map_err(classify_sqlite_error)?;
    Ok(())
}

fn apply_migrations(connection: &mut Connection, current: u32) -> Result<(), OpenFailure> {
    for migration in MIGRATIONS
        .iter()
        .filter(|migration| migration.version > current)
    {
        run_migration(connection, migration)?;
    }
    Ok(())
}

fn run_migration(connection: &mut Connection, migration: &Migration) -> Result<(), OpenFailure> {
    let transaction = connection.transaction().map_err(classify_sqlite_error)?;
    transaction
        .execute_batch(migration.sql)
        .map_err(classify_sqlite_error)?;
    transaction
        .pragma_update(None, "user_version", migration.version)
        .map_err(classify_sqlite_error)?;
    transaction.commit().map_err(classify_sqlite_error)?;
    Ok(())
}

fn classify_sqlite_error(error: rusqlite::Error) -> OpenFailure {
    if is_corruption(&error) {
        OpenFailure::Corrupt
    } else {
        OpenFailure::Other(StoreError::backend(error))
    }
}

const fn is_corruption(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(details, _)
            if matches!(
                details.code,
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase
            )
    )
}

fn default_data_dir() -> Result<PathBuf, StoreError> {
    let base = BaseDirs::new().ok_or_else(|| {
        StoreError::Environment("platform data directory is unavailable".to_owned())
    })?;
    Ok(base.data_dir().join(APP_DIR_NAME))
}

fn quarantine_database(path: &Path, timestamp: u64) -> Result<Quarantine, StoreError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        StoreError::Corrupt(format!("store path {} has no file name", path.display()))
    })?;
    let base = format!("{}.corrupt-{timestamp}", file_name.to_string_lossy());
    let mut target = parent.join(&base);
    let mut suffix: u32 = 1;
    while target.exists() {
        target = parent.join(format!("{base}-{suffix}"));
        suffix = suffix.saturating_add(1);
    }
    fs::rename(path, &target).map_err(|error| {
        StoreError::Corrupt(format!("could not quarantine {}: {error}", path.display()))
    })?;
    let mut side_file_failures = Vec::new();
    for suffix in ["-wal", "-shm"] {
        let source = append_os_suffix(path, suffix);
        if source.exists() {
            let destination = append_os_suffix(&target, suffix);
            if let Err(error) = fs::rename(&source, &destination) {
                side_file_failures.push(format!("{}: {error}", source.display()));
            }
        }
    }
    Ok(Quarantine {
        path: target,
        side_file_failures,
    })
}

fn append_os_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn ensure_playlist_exists(
    connection: &Connection,
    playlist_id: &PlaylistId,
) -> Result<(), StoreError> {
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM local_playlists WHERE id = ?1)",
            params![playlist_id.as_str()],
            |row| row.get(0),
        )
        .map_err(StoreError::backend)?;
    if exists == 0 {
        return Err(StoreError::NotFound(format!("playlist {playlist_id}")));
    }
    Ok(())
}

fn load_track_ids(
    connection: &Connection,
    playlist_id: &PlaylistId,
) -> Result<Vec<TrackId>, StoreError> {
    let mut statement = connection
        .prepare(
            "SELECT track_id FROM local_playlist_tracks \
             WHERE playlist_id = ?1 ORDER BY position ASC",
        )
        .map_err(StoreError::backend)?;
    let rows = statement
        .query_map(params![playlist_id.as_str()], |row| row.get::<_, String>(0))
        .map_err(StoreError::backend)?;
    let mut tracks = Vec::new();
    for row in rows {
        tracks.push(TrackId::new(row.map_err(StoreError::backend)?));
    }
    Ok(tracks)
}

fn mutate_tracks(
    connection: &mut Connection,
    playlist_id: &PlaylistId,
    mutate: impl FnOnce(&mut Vec<TrackId>) -> Result<(), PlaylistRuleError>,
) -> Result<(), StoreError> {
    let transaction = connection.transaction().map_err(StoreError::backend)?;
    ensure_playlist_exists(&transaction, playlist_id)?;
    let mut tracks = load_track_ids(&transaction, playlist_id)?;
    mutate(&mut tracks)?;
    write_tracks(&transaction, playlist_id, &tracks)?;
    transaction.commit().map_err(StoreError::backend)?;
    Ok(())
}

fn write_tracks(
    transaction: &Transaction<'_>,
    playlist_id: &PlaylistId,
    tracks: &[TrackId],
) -> Result<(), StoreError> {
    transaction
        .execute(
            "DELETE FROM local_playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id.as_str()],
        )
        .map_err(StoreError::backend)?;
    transaction
        .execute(
            "UPDATE local_playlists SET updated_at = ?1 WHERE id = ?2",
            params![now_unix_seconds_i64(), playlist_id.as_str()],
        )
        .map_err(StoreError::backend)?;
    let mut insert = transaction
        .prepare(
            "INSERT INTO local_playlist_tracks (playlist_id, track_id, position) \
             VALUES (?1, ?2, ?3)",
        )
        .map_err(StoreError::backend)?;
    for (position, track_id) in tracks.iter().enumerate() {
        let position = i64::try_from(position).map_err(|_| {
            StoreError::InvalidData("track position exceeds the supported range".to_owned())
        })?;
        insert
            .execute(params![playlist_id.as_str(), track_id.as_str(), position])
            .map_err(StoreError::backend)?;
    }
    Ok(())
}

fn track_count_from_i64(count: i64) -> Result<u32, StoreError> {
    u32::try_from(count)
        .map_err(|_| StoreError::InvalidData(format!("invalid track count {count}")))
}

struct RawIndexedTrack {
    id: String,
    folder_id: String,
    relative_path: String,
    title: String,
    artist: String,
    album: Option<String>,
    track_number: Option<i64>,
    disc_number: Option<i64>,
    year: Option<i64>,
    genre: Option<String>,
    duration_ms: Option<i64>,
    codec: String,
    sample_rate_hz: Option<i64>,
    bit_depth: Option<i64>,
    channels: Option<i64>,
    file_size: i64,
    modified_at: i64,
}

impl RawIndexedTrack {
    fn into_indexed(self) -> Result<IndexedTrack, StoreError> {
        Ok(IndexedTrack {
            id: TrackId::new(self.id),
            folder_id: self.folder_id,
            relative_path: self.relative_path,
            title: self.title,
            artist: self.artist,
            album: self.album,
            track_number: optional_i64_to_u32(self.track_number)?,
            disc_number: optional_i64_to_u32(self.disc_number)?,
            year: optional_i64_to_u16(self.year)?,
            genre: self.genre,
            duration_ms: optional_i64_to_u64(self.duration_ms)?,
            codec: self.codec,
            sample_rate_hz: optional_i64_to_u32(self.sample_rate_hz)?,
            bit_depth: optional_i64_to_u8(self.bit_depth)?,
            channels: optional_i64_to_u8(self.channels)?,
            file_size: i64_to_u64(self.file_size)?,
            modified_at: self.modified_at,
        })
    }
}

fn validate_setting_key(key: &str) -> Result<(), StoreError> {
    if key.trim().is_empty() {
        return Err(StoreError::InvalidData("setting key is empty".to_owned()));
    }
    Ok(())
}

fn validate_provider_id(provider_id: &str) -> Result<(), StoreError> {
    if provider_id.trim().is_empty() {
        return Err(StoreError::InvalidData(
            "cache provider id is empty".to_owned(),
        ));
    }
    Ok(())
}

fn validate_cache_key(provider_id: &str, entity_id: &str) -> Result<(), StoreError> {
    validate_provider_id(provider_id)?;
    if entity_id.trim().is_empty() {
        return Err(StoreError::InvalidData(
            "cache entity id is empty".to_owned(),
        ));
    }
    Ok(())
}

fn validate_cache_payload(payload: &str) -> Result<(), StoreError> {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(serde_json::Value::Object(_)) => Ok(()),
        Ok(_) => Err(StoreError::InvalidData(
            "cache payload is not a JSON object".to_owned(),
        )),
        Err(error) => Err(StoreError::InvalidData(format!(
            "cache payload is not valid JSON: {error}"
        ))),
    }
}

fn cache_stale_cutoff(now_unix_seconds: i64, policy: &CachePolicy) -> i64 {
    let window = i64::try_from(policy.stale_window.as_secs()).unwrap_or(i64::MAX);
    now_unix_seconds.saturating_sub(window)
}

/// Runs post-commit incremental-vacuum maintenance on a best-effort basis.
///
/// The write or purge is already committed when this runs. A vacuum failure
/// (for example under disk pressure) must not turn the completed operation
/// into an error or lose its reclaimed-bytes result; the next cache operation
/// retries the maintenance.
fn vacuum_after_commit(connection: &Connection, policy: &CachePolicy) {
    let _maintenance = vacuum_if_needed(connection, policy);
}

/// Runs `VACUUM` after a committed purge-all on a best-effort basis.
///
/// The deletion is already committed; a vacuum failure must not turn the
/// purge into an error or lose its reclaimed-bytes result.
fn full_vacuum_after_commit(connection: &Connection) {
    let _maintenance = connection.execute_batch("VACUUM");
}

fn vacuum_if_needed(connection: &Connection, policy: &CachePolicy) -> Result<(), StoreError> {
    let free_pages: i64 = connection
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .map_err(StoreError::backend)?;
    let page_size: i64 = connection
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .map_err(StoreError::backend)?;
    let free_bytes = u64::try_from(free_pages)
        .unwrap_or(0)
        .saturating_mul(u64::try_from(page_size).unwrap_or(0));
    if free_bytes > policy.incremental_vacuum_threshold_bytes {
        // `PRAGMA incremental_vacuum` returns one row per reclaimed page (or
        // step); `execute_batch` steps a row-returning PRAGMA only once, so
        // drain every row to reclaim the whole freelist.
        let mut statement = connection
            .prepare("PRAGMA incremental_vacuum")
            .map_err(StoreError::backend)?;
        let mut rows = statement.query([]).map_err(StoreError::backend)?;
        while rows.next().map_err(StoreError::backend)?.is_some() {}
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> Result<(), StoreError> {
    let parsed = Path::new(path);
    let valid = !path.is_empty()
        && !path.contains('\0')
        && !parsed.is_absolute()
        && parsed
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if valid {
        Ok(())
    } else {
        Err(StoreError::InvalidData(format!(
            "invalid relative path {path:?}"
        )))
    }
}

fn ensure_folder_exists(connection: &Connection, folder_id: &str) -> Result<(), StoreError> {
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM library_folders WHERE id = ?1)",
            params![folder_id],
            |row| row.get(0),
        )
        .map_err(StoreError::backend)?;
    if exists == 0 {
        return Err(StoreError::NotFound(format!("library folder {folder_id}")));
    }
    Ok(())
}

fn u64_to_i64(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value)
        .map_err(|_| StoreError::InvalidData(format!("value {value} exceeds the supported range")))
}

fn optional_u64_to_i64(value: Option<u64>) -> Result<Option<i64>, StoreError> {
    value.map(u64_to_i64).transpose()
}

fn optional_u32_to_i64(value: Option<u32>) -> Option<i64> {
    value.map(i64::from)
}

fn i64_to_u64(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(|_| StoreError::InvalidData(format!("invalid count {value}")))
}

fn optional_i64_to_u64(value: Option<i64>) -> Result<Option<u64>, StoreError> {
    value.map(i64_to_u64).transpose()
}

fn optional_i64_to_u32(value: Option<i64>) -> Result<Option<u32>, StoreError> {
    value
        .map(|raw| {
            u32::try_from(raw).map_err(|_| StoreError::InvalidData(format!("invalid count {raw}")))
        })
        .transpose()
}

fn optional_i64_to_u16(value: Option<i64>) -> Result<Option<u16>, StoreError> {
    value
        .map(|raw| {
            u16::try_from(raw).map_err(|_| StoreError::InvalidData(format!("invalid year {raw}")))
        })
        .transpose()
}

fn optional_i64_to_u8(value: Option<i64>) -> Result<Option<u8>, StoreError> {
    value
        .map(|raw| {
            u8::try_from(raw)
                .map_err(|_| StoreError::InvalidData(format!("invalid audio property {raw}")))
        })
        .transpose()
}

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn now_unix_seconds_i64() -> i64 {
    i64::try_from(now_unix_seconds()).unwrap_or(i64::MAX)
}
