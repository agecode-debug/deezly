//! SQLite store: schema v1, playlist CRUD, queue snapshot, and quarantine.

use std::fmt;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deezly_domain::ids::{PlaylistId, TrackId};
use deezly_domain::model::Playlist;
use deezly_domain::playlist::{self, PlaylistRuleError};
use deezly_domain::snapshot::QueueSnapshot;
use deezly_domain::store::{LocalPlaylistStore, QueueSnapshotStore, StoreError};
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
    apply_migrations(connection, found)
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

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn now_unix_seconds_i64() -> i64 {
    i64::try_from(now_unix_seconds()).unwrap_or(i64::MAX)
}
