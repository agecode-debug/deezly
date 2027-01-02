use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use deezly_domain::ids::{PlaylistId, TrackId};
use deezly_domain::model::RepeatMode;
use deezly_domain::playlist::PlaylistRuleError;
use deezly_domain::snapshot::{QUEUE_SNAPSHOT_VERSION, QueueItem, QueueSnapshot, SnapshotError};
use deezly_domain::store::{
    CacheEntityKind, CacheEntry, CacheFreshness, CachePolicy, IndexedTrack, LibraryFolder,
    LibraryIndex, LocalFavouritesStore, LocalPlaylistStore, MetadataCache, QueueSnapshotStore,
    SettingsStore, StoreError,
};
use rusqlite::{Connection, ErrorCode, params};

use crate::store::SqliteStore;
use crate::{APP_DIR_NAME, DATABASE_FILE_NAME, SCHEMA_VERSION};

fn opened_memory() -> SqliteStore {
    SqliteStore::open_in_memory().unwrap().store
}

fn sample_snapshot() -> QueueSnapshot {
    QueueSnapshot {
        version: QUEUE_SNAPSHOT_VERSION,
        items: vec![
            QueueItem {
                provider_id: "fake".to_owned(),
                track_id: TrackId::new("track-1"),
                title: "First".to_owned(),
                artist: "Artist".to_owned(),
            },
            QueueItem {
                provider_id: "fake".to_owned(),
                track_id: TrackId::new("track-2"),
                title: "Second".to_owned(),
                artist: "Other".to_owned(),
            },
        ],
        current_index: Some(1),
        position_ms: 4_321,
        shuffle: true,
        repeat: RepeatMode::All,
    }
}

async fn pragma_value(store: &SqliteStore, pragma: &'static str) -> String {
    store
        .with_connection(move |connection| {
            let value: rusqlite::types::Value = connection
                .query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0))
                .map_err(StoreError::backend)?;
            Ok(match value {
                rusqlite::types::Value::Integer(integer) => integer.to_string(),
                rusqlite::types::Value::Real(real) => real.to_string(),
                rusqlite::types::Value::Text(text) => text,
                rusqlite::types::Value::Blob(_) => "blob".to_owned(),
                rusqlite::types::Value::Null => "null".to_owned(),
            })
        })
        .await
        .unwrap()
}

async fn scalar_i64(store: &SqliteStore, sql: &'static str) -> i64 {
    store
        .with_connection(move |connection| {
            let value: i64 = connection
                .query_row(sql, [], |row| row.get(0))
                .map_err(StoreError::backend)?;
            Ok(value)
        })
        .await
        .unwrap()
}

async fn table_names(store: &SqliteStore) -> Vec<String> {
    store
        .with_connection(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT name FROM sqlite_master \
                     WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )
                .map_err(StoreError::backend)?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(StoreError::backend)?;
            let mut names = Vec::new();
            for row in rows {
                names.push(row.map_err(StoreError::backend)?);
            }
            Ok(names)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn file_store_applies_pragmas_schema_and_mode() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    let opened = SqliteStore::open(&path).unwrap();
    assert!(opened.quarantined.is_none());
    let store = opened.store;

    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(pragma_value(&store, "journal_mode").await, "wal");
    assert_eq!(pragma_value(&store, "foreign_keys").await, "1");
    assert_eq!(pragma_value(&store, "synchronous").await, "1");
    assert_eq!(pragma_value(&store, "busy_timeout").await, "5000");
    assert_eq!(pragma_value(&store, "auto_vacuum").await, "2");
    assert_eq!(
        scalar_i64(&store, "PRAGMA user_version").await,
        i64::from(SCHEMA_VERSION)
    );
    assert_eq!(
        table_names(&store).await,
        [
            "library_folders",
            "library_tracks",
            "local_favourites",
            "local_playlist_tracks",
            "local_playlists",
            "metadata_cache",
            "queue_snapshot",
            "settings",
        ]
    );
}

#[tokio::test]
async fn memory_store_applies_pragmas_and_schema() {
    let store = opened_memory();
    assert_eq!(pragma_value(&store, "journal_mode").await, "memory");
    assert_eq!(pragma_value(&store, "foreign_keys").await, "1");
    assert_eq!(pragma_value(&store, "synchronous").await, "1");
    assert_eq!(pragma_value(&store, "busy_timeout").await, "5000");
    assert_eq!(pragma_value(&store, "auto_vacuum").await, "2");
    assert_eq!(
        scalar_i64(&store, "PRAGMA user_version").await,
        i64::from(SCHEMA_VERSION)
    );
    assert_eq!(
        table_names(&store).await,
        [
            "library_folders",
            "library_tracks",
            "local_favourites",
            "local_playlist_tracks",
            "local_playlists",
            "metadata_cache",
            "queue_snapshot",
            "settings",
        ]
    );
}

#[tokio::test]
async fn actor_runs_on_dedicated_worker_thread() {
    let store = opened_memory();
    let name = store
        .with_connection(|_| Ok(std::thread::current().name().map(str::to_owned)))
        .await
        .unwrap();
    assert_eq!(name.as_deref(), Some("deezly-store"));
}

#[tokio::test]
async fn playlist_crud_and_ordering_round_trip() {
    let store = opened_memory();
    assert_eq!(store.list_playlists().await.unwrap().len(), 0);

    let first = store.create_playlist("  Road trip  ").await.unwrap();
    assert_eq!(first.title, "Road trip");
    assert_eq!(first.track_count, Some(0));
    let second = store.create_playlist("Focus").await.unwrap();
    assert_ne!(first.id, second.id);

    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, first.id);
    assert_eq!(listed[1].id, second.id);

    let renamed = store
        .rename_playlist(&first.id, "Night drive")
        .await
        .unwrap();
    assert_eq!(renamed.title, "Night drive");

    let a = TrackId::new("a");
    let b = TrackId::new("b");
    let c = TrackId::new("c");
    store.add_track(&first.id, &a).await.unwrap();
    store.add_track(&first.id, &b).await.unwrap();
    store.add_track(&first.id, &c).await.unwrap();
    assert_eq!(
        store.playlist_track_ids(&first.id).await.unwrap(),
        [a.clone(), b.clone(), c.clone()]
    );
    assert!(matches!(
        store.add_track(&first.id, &a).await,
        Err(StoreError::Rule(PlaylistRuleError::DuplicateTrack(_)))
    ));

    store.reorder_track(&first.id, &c, 0).await.unwrap();
    assert_eq!(
        store.playlist_track_ids(&first.id).await.unwrap(),
        [c.clone(), a.clone(), b.clone()]
    );
    store.remove_track(&first.id, &a).await.unwrap();
    assert_eq!(
        store.playlist_track_ids(&first.id).await.unwrap(),
        [c.clone(), b.clone()]
    );
    assert!(matches!(
        store.remove_track(&first.id, &a).await,
        Err(StoreError::Rule(PlaylistRuleError::TrackNotInPlaylist(_)))
    ));

    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed[0].track_count, Some(2));

    store.delete_playlist(&first.id).await.unwrap();
    assert!(matches!(
        store.delete_playlist(&first.id).await,
        Err(StoreError::NotFound(_))
    ));
    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, second.id);
}

#[tokio::test]
async fn invalid_inputs_and_missing_playlists_return_typed_errors() {
    let store = opened_memory();
    assert!(matches!(
        store.create_playlist("   ").await,
        Err(StoreError::Rule(PlaylistRuleError::EmptyTitle))
    ));
    let playlist = store.create_playlist("List").await.unwrap();
    assert!(matches!(
        store.rename_playlist(&playlist.id, "bad\nname").await,
        Err(StoreError::Rule(
            PlaylistRuleError::TitleHasControlCharacter
        ))
    ));
    assert!(matches!(
        store
            .rename_playlist(&PlaylistId::new("missing"), "Name")
            .await,
        Err(StoreError::NotFound(_))
    ));
    let missing = PlaylistId::new("missing");
    let track = TrackId::new("t");
    assert!(matches!(
        store.playlist_track_ids(&missing).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.add_track(&missing, &track).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.reorder_track(&playlist.id, &track, 0).await,
        Err(StoreError::Rule(PlaylistRuleError::IndexOutOfRange {
            index: 0,
            len: 0
        }))
    ));
    store.add_track(&playlist.id, &track).await.unwrap();
    assert!(matches!(
        store
            .reorder_track(&playlist.id, &TrackId::new("absent"), 0)
            .await,
        Err(StoreError::Rule(PlaylistRuleError::TrackNotInPlaylist(_)))
    ));
    assert!(matches!(
        store.reorder_track(&playlist.id, &track, 1).await,
        Err(StoreError::Rule(PlaylistRuleError::IndexOutOfRange { .. }))
    ));
}

#[tokio::test]
async fn queue_snapshot_round_trip_replace_and_clear() {
    let store = opened_memory();
    assert!(store.load_queue_snapshot().await.unwrap().is_none());

    let snapshot = sample_snapshot();
    store.save_queue_snapshot(&snapshot).await.unwrap();
    assert_eq!(
        store.load_queue_snapshot().await.unwrap(),
        Some(snapshot.clone())
    );

    let mut updated = snapshot;
    updated.position_ms = 9_999;
    updated.shuffle = false;
    store.save_queue_snapshot(&updated).await.unwrap();
    assert_eq!(store.load_queue_snapshot().await.unwrap(), Some(updated));

    let count = scalar_i64(&store, "SELECT COUNT(*) FROM queue_snapshot").await;
    assert_eq!(count, 1);

    store.clear_queue_snapshot().await.unwrap();
    assert!(store.load_queue_snapshot().await.unwrap().is_none());
}

#[tokio::test]
async fn invalid_queue_snapshot_is_rejected_before_writing() {
    let store = opened_memory();
    let mut snapshot = sample_snapshot();
    snapshot.version = 2;
    assert!(matches!(
        store.save_queue_snapshot(&snapshot).await,
        Err(StoreError::Snapshot(SnapshotError::UnsupportedVersion {
            found: 2,
            supported: 1
        }))
    ));
    snapshot = sample_snapshot();
    snapshot.current_index = Some(5);
    assert!(matches!(
        store.save_queue_snapshot(&snapshot).await,
        Err(StoreError::Snapshot(
            SnapshotError::CurrentIndexOutOfRange { .. }
        ))
    ));
    assert!(store.load_queue_snapshot().await.unwrap().is_none());
}

#[tokio::test]
async fn unreadable_queue_snapshot_is_discarded_alone() {
    let store = opened_memory();
    let playlist = store.create_playlist("Kept").await.unwrap();
    store.save_queue_snapshot(&sample_snapshot()).await.unwrap();
    store
        .with_connection(|connection| {
            connection
                .execute(
                    "UPDATE queue_snapshot SET document = '{broken' WHERE id = 1",
                    [],
                )
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(store.load_queue_snapshot().await.unwrap().is_none());
    let rows = scalar_i64(&store, "SELECT COUNT(*) FROM queue_snapshot").await;
    assert_eq!(rows, 0);
    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, playlist.id);
}

#[tokio::test]
async fn write_failure_rolls_back_and_connection_stays_usable() {
    let store = opened_memory();
    let kept = store.create_playlist("Kept").await.unwrap();
    store
        .with_connection(|connection| {
            connection
                .execute_batch("PRAGMA query_only = ON")
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();

    assert!(matches!(
        store.create_playlist("Lost").await,
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        store.rename_playlist(&kept.id, "Lost").await,
        Err(StoreError::Backend(_))
    ));
    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "Kept");

    store
        .with_connection(|connection| {
            connection
                .execute_batch("PRAGMA query_only = OFF")
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();
    let after = store.create_playlist("After").await.unwrap();
    assert_eq!(after.title, "After");
    assert_eq!(store.list_playlists().await.unwrap().len(), 2);
}

#[tokio::test]
async fn concurrent_requests_are_serialised_without_loss() {
    let store = opened_memory();
    let (first, second) = tokio::join!(store.create_playlist("One"), store.create_playlist("Two"));
    first.unwrap();
    second.unwrap();
    let mut titles: Vec<String> = store
        .list_playlists()
        .await
        .unwrap()
        .into_iter()
        .map(|playlist| playlist.title)
        .collect();
    titles.sort();
    assert_eq!(titles, ["One", "Two"]);
}

#[tokio::test]
async fn corrupt_file_is_quarantined_with_side_files_and_unrelated_files_kept() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    fs::write(&path, b"this is not a sqlite database file at all").unwrap();
    fs::write(directory.path().join("deezly.db-wal"), b"stale wal").unwrap();
    fs::write(directory.path().join("deezly.db-shm"), b"stale shm").unwrap();
    let unrelated = directory.path().join("unrelated.txt");
    fs::write(&unrelated, b"keep me").unwrap();

    let opened = SqliteStore::open(&path).unwrap();
    let quarantine = opened.quarantined.expect("quarantine report");
    assert_eq!(quarantine.side_file_failures.len(), 0);
    let name = quarantine.path.file_name().unwrap().to_string_lossy();
    assert!(name.starts_with("deezly.db.corrupt-"), "name: {name}");
    assert!(quarantine.path.exists());
    let mut wal = quarantine.path.as_os_str().to_os_string();
    wal.push("-wal");
    assert!(Path::new(&wal).exists(), "quarantined wal side file");
    let mut shm = quarantine.path.as_os_str().to_os_string();
    shm.push("-shm");
    assert!(Path::new(&shm).exists(), "quarantined shm side file");
    assert_eq!(fs::read(&unrelated).unwrap(), b"keep me");

    let store = opened.store;
    store.create_playlist("Fresh").await.unwrap();
    assert_eq!(store.list_playlists().await.unwrap().len(), 1);
    drop(store);
    let reopened = SqliteStore::open(&path).unwrap();
    assert!(reopened.quarantined.is_none());
    assert_eq!(reopened.store.list_playlists().await.unwrap().len(), 1);
}

#[tokio::test]
async fn corrupt_sqlite_file_fails_quick_check_and_is_quarantined() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    {
        let opened = SqliteStore::open(&path).unwrap();
        let store = opened.store;
        let playlist = store.create_playlist("Many").await.unwrap();
        for index in 0..40 {
            store
                .add_track(&playlist.id, &TrackId::new(format!("track-{index}")))
                .await
                .unwrap();
        }
    }
    let mut bytes = fs::read(&path).unwrap();
    assert!(bytes.len() > 8_192);
    let corrupt_end = bytes.len().min(12_288);
    for byte in &mut bytes[4_096..corrupt_end] {
        *byte = 0xFF;
    }
    fs::write(&path, &bytes).unwrap();

    let opened = SqliteStore::open(&path).unwrap();
    let quarantine = opened.quarantined.expect("quarantine report");
    assert!(
        quarantine
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("deezly.db.corrupt-")
    );
    assert_eq!(opened.store.list_playlists().await.unwrap().len(), 0);
    opened.store.create_playlist("Fresh").await.unwrap();
    assert_eq!(opened.store.list_playlists().await.unwrap().len(), 1);
}

#[tokio::test]
async fn newer_schema_is_refused_without_touching_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("CREATE TABLE marker (value TEXT); PRAGMA user_version = 4;")
            .unwrap();
    }
    let bytes_before = fs::read(&path).unwrap();

    let error = SqliteStore::open(&path).unwrap_err();
    assert!(matches!(
        error,
        StoreError::NewerSchema {
            found: 4,
            supported: 3
        }
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes_before);
    let entries: Vec<_> = fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, [std::ffi::OsString::from(DATABASE_FILE_NAME)]);
}

#[tokio::test]
async fn reopened_file_keeps_playlists_after_worker_is_joined() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    let playlist_id;
    {
        let opened = SqliteStore::open(&path).unwrap();
        let store = opened.store;
        let playlist = store.create_playlist("Persisted").await.unwrap();
        playlist_id = playlist.id;
        store
            .add_track(&playlist_id, &TrackId::new("t1"))
            .await
            .unwrap();
    }
    let opened = SqliteStore::open(&path).unwrap();
    assert!(opened.quarantined.is_none());
    let listed = opened.store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, playlist_id);
    assert_eq!(listed[0].track_count, Some(1));
    assert_eq!(
        opened.store.playlist_track_ids(&playlist_id).await.unwrap(),
        [TrackId::new("t1")]
    );
}

fn sample_folder(id: &str, display_path: &str, added_at: i64) -> LibraryFolder {
    LibraryFolder {
        id: id.to_owned(),
        bookmark: Vec::new(),
        display_path: display_path.to_owned(),
        added_at,
    }
}

fn sample_indexed(id: &str, folder_id: &str, relative_path: &str) -> IndexedTrack {
    IndexedTrack {
        id: TrackId::new(id),
        folder_id: folder_id.to_owned(),
        relative_path: relative_path.to_owned(),
        title: "Title".to_owned(),
        artist: "Artist".to_owned(),
        album: Some("Album".to_owned()),
        track_number: Some(3),
        disc_number: Some(2),
        year: Some(2024),
        genre: Some("Electronic".to_owned()),
        duration_ms: Some(123_456),
        codec: "flac".to_owned(),
        sample_rate_hz: Some(44_100),
        bit_depth: Some(24),
        channels: Some(2),
        file_size: 9_876_543,
        modified_at: 1_700_000_000,
    }
}

#[tokio::test]
async fn v1_database_migrates_to_v3_preserving_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    let snapshot = sample_snapshot();
    let document = serde_json::to_string(&snapshot).unwrap();
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(include_str!("migrations/0001_initial.sql"))
            .unwrap();
        connection
            .execute_batch("PRAGMA user_version = 1;")
            .unwrap();
        connection
            .execute(
                "INSERT INTO local_playlists (id, name, created_at, updated_at) \
                 VALUES ('legacy', 'Legacy', 1, 1)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO local_playlist_tracks (playlist_id, track_id, position) \
                 VALUES ('legacy', 't1', 0)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO queue_snapshot (id, document, updated_at) VALUES (1, ?1, 1)",
                [document],
            )
            .unwrap();
    }

    let opened = SqliteStore::open(&path).unwrap();
    assert!(opened.quarantined.is_none());
    let store = opened.store;
    assert_eq!(
        scalar_i64(&store, "PRAGMA user_version").await,
        i64::from(SCHEMA_VERSION)
    );
    assert_eq!(
        table_names(&store).await,
        [
            "library_folders",
            "library_tracks",
            "local_favourites",
            "local_playlist_tracks",
            "local_playlists",
            "metadata_cache",
            "queue_snapshot",
            "settings",
        ]
    );
    let playlists = store.list_playlists().await.unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].id, PlaylistId::new("legacy"));
    assert_eq!(playlists[0].title, "Legacy");
    assert_eq!(playlists[0].track_count, Some(1));
    assert_eq!(
        store.playlist_track_ids(&playlists[0].id).await.unwrap(),
        [TrackId::new("t1")]
    );
    assert_eq!(store.load_queue_snapshot().await.unwrap(), Some(snapshot));
    assert_eq!(
        store.list_folders().await.unwrap(),
        Vec::<LibraryFolder>::new()
    );
    assert_eq!(
        store.list_tracks().await.unwrap(),
        Vec::<IndexedTrack>::new()
    );
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        Vec::<TrackId>::new()
    );
}

#[tokio::test]
async fn library_index_crud_replaces_and_cascades() {
    let store = opened_memory();
    let folder = sample_folder("local-folder-1", "/Music/One", 100);
    store.upsert_folder(&folder).await.unwrap();
    let second = sample_folder("local-folder-2", "/Music/Two", 200);
    store.upsert_folder(&second).await.unwrap();
    let listed = store.list_folders().await.unwrap();
    assert_eq!(listed, vec![folder.clone(), second.clone()]);

    let mut updated = sample_folder("local-folder-1", "/Music/One Renamed", 999);
    updated.bookmark = vec![1, 2, 3];
    store.upsert_folder(&updated).await.unwrap();
    let listed = store.list_folders().await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].display_path, "/Music/One Renamed");
    assert_eq!(listed[0].bookmark, vec![1, 2, 3]);
    assert_eq!(listed[0].added_at, 100);

    let first = sample_indexed("local-track-1", "local-folder-1", "a.flac");
    let nested = sample_indexed("local-track-2", "local-folder-1", "sub/b.mp3");
    let tracks = vec![first.clone(), nested.clone()];
    store
        .replace_folder_tracks("local-folder-1", &tracks)
        .await
        .unwrap();
    assert_eq!(store.list_tracks().await.unwrap(), tracks);

    let mut minimal = sample_indexed("local-track-3", "local-folder-1", "c.wav");
    minimal.album = None;
    minimal.track_number = None;
    minimal.disc_number = None;
    minimal.year = None;
    minimal.genre = None;
    minimal.duration_ms = None;
    minimal.sample_rate_hz = None;
    minimal.bit_depth = None;
    minimal.channels = None;
    store
        .replace_folder_tracks("local-folder-1", std::slice::from_ref(&minimal))
        .await
        .unwrap();
    assert_eq!(store.list_tracks().await.unwrap(), vec![minimal]);

    store.remove_folder("local-folder-1").await.unwrap();
    assert_eq!(
        store.list_tracks().await.unwrap(),
        Vec::<IndexedTrack>::new()
    );
    assert_eq!(store.list_folders().await.unwrap(), vec![second]);
    assert!(matches!(
        store.remove_folder("local-folder-1").await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn library_index_rejects_invalid_inputs() {
    let store = opened_memory();
    assert!(matches!(
        store.upsert_folder(&sample_folder("  ", "/Music", 1)).await,
        Err(StoreError::InvalidData(_))
    ));
    let missing = sample_indexed("local-track-1", "missing", "a.flac");
    assert!(matches!(
        store
            .replace_folder_tracks("missing", std::slice::from_ref(&missing))
            .await,
        Err(StoreError::NotFound(_))
    ));
    store
        .upsert_folder(&sample_folder("f1", "/Music", 1))
        .await
        .unwrap();
    let foreign = sample_indexed("local-track-1", "other", "a.flac");
    assert!(matches!(
        store
            .replace_folder_tracks("f1", std::slice::from_ref(&foreign))
            .await,
        Err(StoreError::InvalidData(_))
    ));
    for bad_path in ["/absolute.flac", "../escape.flac", "a/../b.flac", "", "."] {
        let bad = sample_indexed("local-track-1", "f1", bad_path);
        assert!(
            matches!(
                store
                    .replace_folder_tracks("f1", std::slice::from_ref(&bad))
                    .await,
                Err(StoreError::InvalidData(_))
            ),
            "path {bad_path:?}"
        );
    }
    assert_eq!(
        store.list_tracks().await.unwrap(),
        Vec::<IndexedTrack>::new()
    );
}

#[tokio::test]
async fn local_favourites_round_trip_and_order() {
    let store = opened_memory();
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        Vec::<TrackId>::new()
    );
    let a = TrackId::new("local-track-a");
    let b = TrackId::new("local-track-b");
    store.set_local_favourite(&a, true).await.unwrap();
    store.set_local_favourite(&a, true).await.unwrap();
    store.set_local_favourite(&b, true).await.unwrap();
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        [a.clone(), b.clone()]
    );
    assert!(store.is_local_favourite(&a).await.unwrap());
    assert!(
        !store
            .is_local_favourite(&TrackId::new("missing"))
            .await
            .unwrap()
    );
    store.set_local_favourite(&a, false).await.unwrap();
    assert!(!store.is_local_favourite(&a).await.unwrap());
    assert_eq!(store.list_local_favourites().await.unwrap(), [b]);
    store
        .set_local_favourite(&TrackId::new("missing"), false)
        .await
        .unwrap();
}

#[tokio::test]
async fn library_write_failure_rolls_back_and_connection_stays_usable() {
    let store = opened_memory();
    let folder = sample_folder("f1", "/Music", 1);
    store.upsert_folder(&folder).await.unwrap();
    let track = sample_indexed("t1", "f1", "a.flac");
    store
        .replace_folder_tracks("f1", std::slice::from_ref(&track))
        .await
        .unwrap();
    store
        .with_connection(|connection| {
            connection
                .execute_batch("PRAGMA query_only = ON")
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();

    assert!(matches!(
        store.replace_folder_tracks("f1", &[]).await,
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        store.set_local_favourite(&TrackId::new("t1"), true).await,
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        store.upsert_folder(&sample_folder("f2", "/Other", 2)).await,
        Err(StoreError::Backend(_))
    ));
    assert_eq!(store.list_tracks().await.unwrap(), vec![track]);
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        Vec::<TrackId>::new()
    );
    assert_eq!(store.list_folders().await.unwrap(), vec![folder]);

    store
        .with_connection(|connection| {
            connection
                .execute_batch("PRAGMA query_only = OFF")
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();
    store
        .set_local_favourite(&TrackId::new("t1"), true)
        .await
        .unwrap();
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        [TrackId::new("t1")]
    );
}

const DAY_SECONDS: i64 = 24 * 60 * 60;
const BASE_TIME: i64 = 1_700_000_000;

fn cache_payload(len: usize) -> String {
    assert!(len >= 8, "payload length must fit the JSON wrapper");
    let mut payload = String::with_capacity(len);
    payload.push_str("{\"p\":\"");
    for _ in 0..len - 8 {
        payload.push('a');
    }
    payload.push_str("\"}");
    assert_eq!(payload.len(), len);
    payload
}

fn cache_entry(
    provider: &str,
    kind: CacheEntityKind,
    entity_id: &str,
    fetched_at: i64,
    payload_len: usize,
) -> CacheEntry {
    CacheEntry {
        provider_id: provider.to_owned(),
        kind,
        entity_id: entity_id.to_owned(),
        payload_json: cache_payload(payload_len),
        fetched_at,
    }
}

fn assert_disk_full(error: &StoreError) {
    let sqlite = match error {
        StoreError::Backend(source) => source.downcast_ref::<rusqlite::Error>(),
        _ => None,
    }
    .expect("store error wraps a rusqlite error");
    assert!(
        matches!(
            sqlite,
            rusqlite::Error::SqliteFailure(details, _) if details.code == ErrorCode::DiskFull
        ),
        "expected SQLITE_FULL, got {sqlite:?}"
    );
}

async fn populate_user_data(store: &SqliteStore) -> (PlaylistId, LibraryFolder, IndexedTrack) {
    let playlist = store.create_playlist("Kept playlist").await.unwrap();
    store
        .add_track(&playlist.id, &TrackId::new("track-1"))
        .await
        .unwrap();
    store.save_queue_snapshot(&sample_snapshot()).await.unwrap();
    let folder = sample_folder("f-legacy", "/Music/Legacy", 10);
    store.upsert_folder(&folder).await.unwrap();
    let track = sample_indexed("t1", "f-legacy", "track.flac");
    store
        .replace_folder_tracks(&folder.id, std::slice::from_ref(&track))
        .await
        .unwrap();
    store
        .set_local_favourite(&TrackId::new("t1"), true)
        .await
        .unwrap();
    store.set_setting("theme", "dark").await.unwrap();
    (playlist.id, folder, track)
}

#[tokio::test]
async fn settings_round_trip_overwrite_and_remove() {
    let store = opened_memory();
    assert_eq!(store.get_setting("theme").await.unwrap(), None);
    assert!(!store.remove_setting("theme").await.unwrap());

    store.set_setting("theme", "dark").await.unwrap();
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("dark".to_owned())
    );
    store.set_setting("theme", "light").await.unwrap();
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("light".to_owned())
    );
    assert!(store.remove_setting("theme").await.unwrap());
    assert!(!store.remove_setting("theme").await.unwrap());
    assert_eq!(store.get_setting("theme").await.unwrap(), None);

    assert!(matches!(
        store.set_setting("", "value").await,
        Err(StoreError::InvalidData(_))
    ));
    assert!(matches!(
        store.set_setting("   ", "value").await,
        Err(StoreError::InvalidData(_))
    ));
    assert!(matches!(
        store.get_setting("").await,
        Err(StoreError::InvalidData(_))
    ));
    assert!(matches!(
        store.remove_setting(" ").await,
        Err(StoreError::InvalidData(_))
    ));

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    {
        let opened = SqliteStore::open(&path).unwrap();
        opened.store.set_setting("language", "fr").await.unwrap();
    }
    let reopened = SqliteStore::open(&path).unwrap();
    assert_eq!(
        reopened.store.get_setting("language").await.unwrap(),
        Some("fr".to_owned())
    );
}

#[tokio::test]
async fn cache_put_get_touch_delete_round_trip() {
    let store = opened_memory();
    let payload = "{\"title\":\"Track\"}".to_owned();
    let payload_size = u64::try_from(payload.len()).unwrap();
    let entry = CacheEntry {
        provider_id: "deezer".to_owned(),
        kind: CacheEntityKind::Track,
        entity_id: "t1".to_owned(),
        payload_json: payload.clone(),
        fetched_at: BASE_TIME,
    };
    assert!(store.put_metadata(&entry).await.unwrap());

    let touched = store
        .get_metadata("deezer", CacheEntityKind::Track, "t1", BASE_TIME + 10)
        .await
        .unwrap()
        .expect("entry is present");
    assert_eq!(touched.provider_id, "deezer");
    assert_eq!(touched.kind, CacheEntityKind::Track);
    assert_eq!(touched.entity_id, "t1");
    assert_eq!(touched.payload_json, payload);
    assert_eq!(touched.size_bytes, payload_size);
    assert_eq!(touched.fetched_at, BASE_TIME);
    assert_eq!(touched.last_used_at, BASE_TIME + 10);
    assert_eq!(
        touched.freshness(&CachePolicy::standard(), BASE_TIME + 10),
        CacheFreshness::Fresh
    );
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats {
            entries: 1,
            total_bytes: payload_size,
        }
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Artist, "t1", BASE_TIME + 10)
            .await
            .unwrap()
            .is_none(),
        "entity kind is part of the cache key"
    );
    assert!(
        store
            .get_metadata("fake", CacheEntityKind::Track, "t1", BASE_TIME + 10)
            .await
            .unwrap()
            .is_none(),
        "provider is part of the cache key"
    );

    let replacement = CacheEntry {
        provider_id: "deezer".to_owned(),
        kind: CacheEntityKind::Track,
        entity_id: "t1".to_owned(),
        payload_json: "{\"title\":\"Replaced\"}".to_owned(),
        fetched_at: BASE_TIME + 20,
    };
    assert!(store.put_metadata(&replacement).await.unwrap());
    let replaced = store
        .get_metadata("deezer", CacheEntityKind::Track, "t1", BASE_TIME + 20)
        .await
        .unwrap()
        .expect("replaced entry");
    assert_eq!(replaced.payload_json, replacement.payload_json);
    assert_eq!(replaced.fetched_at, BASE_TIME + 20);
    assert_eq!(replaced.last_used_at, BASE_TIME + 20);

    assert!(
        store
            .delete_metadata("deezer", CacheEntityKind::Track, "t1")
            .await
            .unwrap()
    );
    assert!(
        !store
            .delete_metadata("deezer", CacheEntityKind::Track, "t1")
            .await
            .unwrap()
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t1", BASE_TIME + 30)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats::default()
    );
}

#[tokio::test]
async fn cache_ttl_stale_window_and_deletion_after_seven_days() {
    let store = opened_memory();
    let entry = cache_entry("deezer", CacheEntityKind::Album, "a1", BASE_TIME, 32);
    assert!(store.put_metadata(&entry).await.unwrap());

    let fresh = store
        .get_metadata(
            "deezer",
            CacheEntityKind::Album,
            "a1",
            BASE_TIME + DAY_SECONDS - 1,
        )
        .await
        .unwrap()
        .expect("fresh entry");
    assert_eq!(
        fresh.freshness(&CachePolicy::standard(), BASE_TIME + DAY_SECONDS - 1),
        CacheFreshness::Fresh
    );

    let at_ttl = store
        .get_metadata(
            "deezer",
            CacheEntityKind::Album,
            "a1",
            BASE_TIME + DAY_SECONDS,
        )
        .await
        .unwrap()
        .expect("entry at TTL boundary is returned as stale");
    assert_eq!(
        at_ttl.freshness(&CachePolicy::standard(), BASE_TIME + DAY_SECONDS),
        CacheFreshness::Stale
    );
    assert_eq!(at_ttl.last_used_at, BASE_TIME + DAY_SECONDS);

    let stale = store
        .get_metadata(
            "deezer",
            CacheEntityKind::Album,
            "a1",
            BASE_TIME + 7 * DAY_SECONDS,
        )
        .await
        .unwrap()
        .expect("entry at stale window boundary is still stale");
    assert_eq!(
        stale.freshness(&CachePolicy::standard(), BASE_TIME + 7 * DAY_SECONDS),
        CacheFreshness::Stale
    );

    let expired = store
        .get_metadata(
            "deezer",
            CacheEntityKind::Album,
            "a1",
            BASE_TIME + 7 * DAY_SECONDS + 1,
        )
        .await
        .unwrap();
    assert!(
        expired.is_none(),
        "entry past seven days is deleted on read"
    );
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats::default()
    );
    assert_eq!(
        scalar_i64(&store, "SELECT COUNT(*) FROM metadata_cache").await,
        0
    );
}

#[tokio::test]
async fn cache_cleanup_deletes_only_expired_entries_and_reports_bytes() {
    let store = opened_memory();
    let expired = cache_entry(
        "deezer",
        CacheEntityKind::Artist,
        "old",
        BASE_TIME - 7 * DAY_SECONDS - 1,
        40,
    );
    let boundary = cache_entry(
        "deezer",
        CacheEntityKind::Artist,
        "boundary",
        BASE_TIME - 7 * DAY_SECONDS,
        48,
    );
    let fresh = cache_entry("fake", CacheEntityKind::Track, "fresh", BASE_TIME - 10, 24);
    assert!(store.put_metadata(&expired).await.unwrap());
    assert!(store.put_metadata(&boundary).await.unwrap());
    assert!(store.put_metadata(&fresh).await.unwrap());

    let first = store.cleanup_expired(BASE_TIME).await.unwrap();
    assert_eq!(first.removed_entries, 1);
    assert_eq!(first.reclaimed_bytes, 40);
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Artist, "old", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Artist, "boundary", BASE_TIME)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .get_metadata("fake", CacheEntityKind::Track, "fresh", BASE_TIME)
            .await
            .unwrap()
            .is_some()
    );

    let second = store.cleanup_expired(BASE_TIME + 1).await.unwrap();
    assert_eq!(second.removed_entries, 1);
    assert_eq!(second.reclaimed_bytes, 48);
    assert_eq!(store.cache_stats().await.unwrap().entries, 1);
    let idle = store.cleanup_expired(BASE_TIME + 1).await.unwrap();
    assert_eq!(idle.removed_entries, 0);
    assert_eq!(idle.reclaimed_bytes, 0);
}

#[tokio::test]
async fn cache_entry_size_limit_refuses_payloads_above_64_kib() {
    let store = opened_memory();
    let limit = CachePolicy::standard().max_entry_bytes;
    assert_eq!(limit, 64 * 1024);

    let oversized = cache_entry(
        "deezer",
        CacheEntityKind::Track,
        "big",
        BASE_TIME,
        limit + 1,
    );
    assert!(!store.put_metadata(&oversized).await.unwrap());
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats::default()
    );

    let at_limit = cache_entry("deezer", CacheEntityKind::Track, "fit", BASE_TIME, limit);
    assert!(store.put_metadata(&at_limit).await.unwrap());
    let stats = store.cache_stats().await.unwrap();
    assert_eq!(stats.entries, 1);
    assert_eq!(stats.total_bytes, u64::try_from(limit).unwrap());
    let stored = store
        .get_metadata("deezer", CacheEntityKind::Track, "fit", BASE_TIME)
        .await
        .unwrap()
        .expect("entry at limit is stored");
    assert_eq!(stored.size_bytes, u64::try_from(limit).unwrap());
}

#[tokio::test]
async fn cache_payload_validation_rejects_invalid_payloads_and_keys() {
    let store = opened_memory();
    for payload in ["{bad", "[1,2]", "\"text\"", "null", "42", "true"] {
        let entry = CacheEntry {
            provider_id: "deezer".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "bad".to_owned(),
            payload_json: payload.to_owned(),
            fetched_at: BASE_TIME,
        };
        assert!(matches!(
            store.put_metadata(&entry).await,
            Err(StoreError::InvalidData(_))
        ));
    }
    let empty_provider = CacheEntry {
        provider_id: " ".to_owned(),
        kind: CacheEntityKind::Track,
        entity_id: "x".to_owned(),
        payload_json: "{}".to_owned(),
        fetched_at: BASE_TIME,
    };
    assert!(matches!(
        store.put_metadata(&empty_provider).await,
        Err(StoreError::InvalidData(_))
    ));
    let empty_entity = CacheEntry {
        provider_id: "deezer".to_owned(),
        kind: CacheEntityKind::Track,
        entity_id: String::new(),
        payload_json: "{}".to_owned(),
        fetched_at: BASE_TIME,
    };
    assert!(matches!(
        store.put_metadata(&empty_entity).await,
        Err(StoreError::InvalidData(_))
    ));
    assert!(matches!(
        store
            .get_metadata("", CacheEntityKind::Track, "x", BASE_TIME)
            .await,
        Err(StoreError::InvalidData(_))
    ));
    assert_eq!(store.cache_stats().await.unwrap().entries, 0);
}

#[tokio::test]
async fn cache_corrupt_entry_deletion_and_entity_kind_constraint() {
    let store = opened_memory();
    let oversized = cache_payload(CachePolicy::standard().max_entry_bytes + 1);
    store
        .with_connection(move |connection| {
            connection
                .execute(
                    "INSERT INTO metadata_cache \
                     (provider_id, entity_kind, entity_id, payload_json, size_bytes, \
                      fetched_at, last_used_at) \
                     VALUES ('deezer', 'artist', 'bad-json', '{bad', 4, ?1, ?1)",
                    [BASE_TIME],
                )
                .map_err(StoreError::backend)?;
            connection
                .execute(
                    "INSERT INTO metadata_cache \
                     (provider_id, entity_kind, entity_id, payload_json, size_bytes, \
                      fetched_at, last_used_at) \
                     VALUES ('deezer', 'artist', 'wrong-size', '{\"a\":1}', 99, ?1, ?1)",
                    [BASE_TIME],
                )
                .map_err(StoreError::backend)?;
            connection
                .execute(
                    "INSERT INTO metadata_cache \
                     (provider_id, entity_kind, entity_id, payload_json, size_bytes, \
                      fetched_at, last_used_at) \
                     VALUES ('deezer', 'artist', 'oversized', ?1, ?2, ?3, ?3)",
                    params![
                        oversized,
                        i64::try_from(CachePolicy::standard().max_entry_bytes + 1).unwrap(),
                        BASE_TIME
                    ],
                )
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(store.cache_stats().await.unwrap().entries, 3);

    for entity_id in ["bad-json", "wrong-size", "oversized"] {
        assert!(
            store
                .get_metadata("deezer", CacheEntityKind::Artist, entity_id, BASE_TIME)
                .await
                .unwrap()
                .is_none(),
            "{entity_id} is deleted as corrupt"
        );
        assert!(
            !store
                .delete_metadata("deezer", CacheEntityKind::Artist, entity_id)
                .await
                .unwrap()
        );
    }
    assert_eq!(store.cache_stats().await.unwrap().entries, 0);

    let rejected = store
        .with_connection(|connection| {
            connection
                .execute(
                    "INSERT INTO metadata_cache \
                     (provider_id, entity_kind, entity_id, payload_json, size_bytes, \
                      fetched_at, last_used_at) \
                     VALUES ('deezer', 'search_page', 'x', '{}', 2, 1, 1)",
                    [],
                )
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await;
    assert!(
        matches!(rejected, Err(StoreError::Backend(_))),
        "only public catalogue entity kinds are accepted"
    );
}

#[tokio::test]
async fn cache_replacing_with_larger_payload_evicts_least_recently_used() {
    let store = opened_memory();
    let policy = CachePolicy::standard();
    let entry_size = policy.max_entry_bytes;
    let cap = policy.max_total_bytes;
    let count = cap / entry_size;
    for index in 0..count - 1 {
        let entity_id = format!("t{index}");
        let fetched_at = BASE_TIME + i64::try_from(index).unwrap();
        let entry = cache_entry(
            "deezer",
            CacheEntityKind::Track,
            &entity_id,
            fetched_at,
            entry_size,
        );
        assert!(store.put_metadata(&entry).await.unwrap(), "{entity_id}");
    }
    let small_one = cache_entry(
        "deezer",
        CacheEntityKind::Track,
        "small-one",
        BASE_TIME + 1_000,
        1024,
    );
    let small_two = cache_entry(
        "deezer",
        CacheEntityKind::Track,
        "small-two",
        BASE_TIME + 1_001,
        1024,
    );
    assert!(store.put_metadata(&small_one).await.unwrap());
    assert!(store.put_metadata(&small_two).await.unwrap());
    let filled = store.cache_stats().await.unwrap();
    assert_eq!(filled.entries, u64::try_from(count + 1).unwrap());
    assert_eq!(
        filled.total_bytes,
        u64::try_from(cap - entry_size + 2 * 1024).unwrap()
    );

    let replacement = cache_entry(
        "deezer",
        CacheEntityKind::Track,
        "small-one",
        BASE_TIME + 2_000,
        entry_size,
    );
    assert!(store.put_metadata(&replacement).await.unwrap());
    let bounded = store.cache_stats().await.unwrap();
    assert_eq!(bounded.entries, u64::try_from(count).unwrap());
    assert_eq!(
        bounded.total_bytes,
        u64::try_from(cap - entry_size + 1024).unwrap()
    );
    assert!(bounded.total_bytes <= u64::try_from(cap).unwrap());
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t0", BASE_TIME + 3_000)
            .await
            .unwrap()
            .is_none(),
        "least recently used entry is evicted when the larger replacement commits"
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t1", BASE_TIME + 3_000)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .get_metadata(
                "deezer",
                CacheEntityKind::Track,
                "small-one",
                BASE_TIME + 3_000
            )
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .get_metadata(
                "deezer",
                CacheEntityKind::Track,
                "small-two",
                BASE_TIME + 3_000
            )
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn cache_lru_eviction_keeps_usage_at_or_below_16_mib() {
    let store = opened_memory();
    let policy = CachePolicy::standard();
    let entry_size = policy.max_entry_bytes;
    let cap = policy.max_total_bytes;
    let count = cap / entry_size;
    assert_eq!(count, 256);
    assert_eq!(cap, 16 * 1024 * 1024);

    for index in 0..count {
        let entity_id = format!("t{index}");
        let fetched_at = BASE_TIME + i64::try_from(index).unwrap();
        let entry = cache_entry(
            "deezer",
            CacheEntityKind::Track,
            &entity_id,
            fetched_at,
            entry_size,
        );
        assert!(store.put_metadata(&entry).await.unwrap(), "{entity_id}");
    }
    let full = store.cache_stats().await.unwrap();
    assert_eq!(full.entries, u64::try_from(count).unwrap());
    assert_eq!(full.total_bytes, u64::try_from(cap).unwrap());

    let touched = store
        .get_metadata("deezer", CacheEntityKind::Track, "t0", BASE_TIME + 10_000)
        .await
        .unwrap()
        .expect("oldest entry is touched");
    assert_eq!(touched.last_used_at, BASE_TIME + 10_000);

    let newest_at = BASE_TIME + i64::try_from(count).unwrap() + 1;
    let newest = cache_entry(
        "deezer",
        CacheEntityKind::Track,
        "t256",
        newest_at,
        entry_size,
    );
    assert!(store.put_metadata(&newest).await.unwrap());

    let bounded = store.cache_stats().await.unwrap();
    assert_eq!(bounded.entries, u64::try_from(count).unwrap());
    assert_eq!(bounded.total_bytes, u64::try_from(cap).unwrap());
    assert!(bounded.total_bytes <= u64::try_from(cap).unwrap());
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t0", BASE_TIME + 20_000)
            .await
            .unwrap()
            .is_some(),
        "touched entry survives LRU eviction"
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t1", BASE_TIME + 20_000)
            .await
            .unwrap()
            .is_none(),
        "least recently used untouched entry is evicted"
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "t256", BASE_TIME + 20_000)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn cache_provider_purge_leaves_other_providers_and_user_data() {
    let store = opened_memory();
    let (playlist_id, folder, track) = populate_user_data(&store).await;
    assert!(
        store
            .put_metadata(&cache_entry(
                "deezer",
                CacheEntityKind::Track,
                "d1",
                BASE_TIME,
                32
            ))
            .await
            .unwrap()
    );
    assert!(
        store
            .put_metadata(&cache_entry(
                "deezer",
                CacheEntityKind::PublicPlaylist,
                "d2",
                BASE_TIME,
                16
            ))
            .await
            .unwrap()
    );
    let playlist_entry = store
        .get_metadata("deezer", CacheEntityKind::PublicPlaylist, "d2", BASE_TIME)
        .await
        .unwrap()
        .expect("public playlist entry is stored");
    assert_eq!(playlist_entry.kind, CacheEntityKind::PublicPlaylist);
    assert!(
        store
            .put_metadata(&cache_entry(
                "fake",
                CacheEntityKind::Track,
                "f1",
                BASE_TIME,
                24
            ))
            .await
            .unwrap()
    );

    let purged = store.purge_provider_cache("deezer").await.unwrap();
    assert_eq!(purged.removed_entries, 2);
    assert_eq!(purged.reclaimed_bytes, 48);
    assert!(matches!(
        store.purge_provider_cache(" ").await,
        Err(StoreError::InvalidData(_))
    ));
    let unknown = store.purge_provider_cache("unknown").await.unwrap();
    assert_eq!(unknown.removed_entries, 0);
    assert_eq!(unknown.reclaimed_bytes, 0);

    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "d1", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::PublicPlaylist, "d2", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    let kept = store
        .get_metadata("fake", CacheEntityKind::Track, "f1", BASE_TIME)
        .await
        .unwrap()
        .expect("other provider entry survives");
    assert_eq!(kept.payload_json, cache_payload(24));
    let stats = store.cache_stats().await.unwrap();
    assert_eq!(stats.entries, 1);
    assert_eq!(stats.total_bytes, 24);

    assert_eq!(store.list_playlists().await.unwrap().len(), 1);
    assert_eq!(store.list_playlists().await.unwrap()[0].id, playlist_id);
    assert_eq!(
        store.playlist_track_ids(&playlist_id).await.unwrap(),
        [TrackId::new("track-1")]
    );
    assert_eq!(
        store.load_queue_snapshot().await.unwrap(),
        Some(sample_snapshot())
    );
    assert_eq!(store.list_folders().await.unwrap(), vec![folder]);
    assert_eq!(store.list_tracks().await.unwrap(), vec![track]);
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        [TrackId::new("t1")]
    );
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("dark".to_owned())
    );
}

#[tokio::test]
async fn purge_all_reports_reclaimed_bytes_and_keeps_user_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    let opened = SqliteStore::open(&path).unwrap();
    let store = opened.store;
    let (playlist_id, folder, track) = populate_user_data(&store).await;
    let policy = CachePolicy::standard();
    let bulk = 8_i64;
    for index in 0..bulk {
        let album = format!("a{index}");
        let track = format!("t{index}");
        assert!(
            store
                .put_metadata(&cache_entry(
                    "deezer",
                    CacheEntityKind::Album,
                    &album,
                    BASE_TIME,
                    policy.max_entry_bytes,
                ))
                .await
                .unwrap()
        );
        assert!(
            store
                .put_metadata(&cache_entry(
                    "fake",
                    CacheEntityKind::Track,
                    &track,
                    BASE_TIME,
                    policy.max_entry_bytes,
                ))
                .await
                .unwrap()
        );
    }
    let pages_before = scalar_i64(&store, "PRAGMA page_count").await;
    let purged = store.purge_all_cache().await.unwrap();
    let expected_entries = u64::try_from(bulk * 2).unwrap();
    assert_eq!(purged.removed_entries, expected_entries);
    assert_eq!(
        purged.reclaimed_bytes,
        expected_entries * u64::try_from(policy.max_entry_bytes).unwrap()
    );
    let pages_after = scalar_i64(&store, "PRAGMA page_count").await;
    assert!(
        pages_after < pages_before,
        "full VACUUM reclaims database pages ({pages_before} -> {pages_after})"
    );
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats::default()
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Album, "a0", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get_metadata("fake", CacheEntityKind::Track, "t0", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(scalar_i64(&store, "PRAGMA freelist_count").await, 0);

    assert_eq!(store.list_playlists().await.unwrap().len(), 1);
    assert_eq!(store.list_playlists().await.unwrap()[0].id, playlist_id);
    assert_eq!(
        store.playlist_track_ids(&playlist_id).await.unwrap(),
        [TrackId::new("track-1")]
    );
    assert_eq!(
        store.load_queue_snapshot().await.unwrap(),
        Some(sample_snapshot())
    );
    assert_eq!(store.list_folders().await.unwrap(), vec![folder]);
    assert_eq!(store.list_tracks().await.unwrap(), vec![track]);
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        [TrackId::new("t1")]
    );
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("dark".to_owned())
    );
    assert_eq!(store.purge_all_cache().await.unwrap().removed_entries, 0);
}

#[tokio::test]
async fn cleanup_reclaims_pages_above_4_mib_with_incremental_vacuum() {
    let directory = tempfile::tempdir().unwrap();
    let big_path = directory.path().join("big.db");
    let big = SqliteStore::open(&big_path).unwrap().store;
    let policy = CachePolicy::standard();
    let count = policy
        .incremental_vacuum_threshold_bytes
        .div_ceil(u64::try_from(policy.max_entry_bytes).unwrap())
        + 2;
    for index in 0..count {
        let entity_id = format!("old{index}");
        assert!(
            big.put_metadata(&cache_entry(
                "deezer",
                CacheEntityKind::Track,
                &entity_id,
                BASE_TIME,
                policy.max_entry_bytes,
            ))
            .await
            .unwrap()
        );
    }
    let big_pages_before = scalar_i64(&big, "PRAGMA page_count").await;
    let purged = big
        .cleanup_expired(BASE_TIME + 7 * DAY_SECONDS + 1)
        .await
        .unwrap();
    let big_pages_after = scalar_i64(&big, "PRAGMA page_count").await;
    assert!(
        big_pages_after < big_pages_before,
        "incremental vacuum truncates the database ({big_pages_before} -> {big_pages_after})"
    );
    assert_eq!(purged.removed_entries, count);
    assert_eq!(
        purged.reclaimed_bytes,
        count * u64::try_from(policy.max_entry_bytes).unwrap()
    );
    assert!(purged.reclaimed_bytes > policy.incremental_vacuum_threshold_bytes);
    assert_eq!(
        scalar_i64(&big, "PRAGMA freelist_count").await,
        0,
        "incremental vacuum runs when free pages exceed 4 MiB"
    );

    let small_path = directory.path().join("small.db");
    let small = SqliteStore::open(&small_path).unwrap().store;
    for index in 0..8 {
        let entity_id = format!("small{index}");
        assert!(
            small
                .put_metadata(&cache_entry(
                    "deezer",
                    CacheEntityKind::Track,
                    &entity_id,
                    BASE_TIME,
                    policy.max_entry_bytes,
                ))
                .await
                .unwrap()
        );
    }
    let removed = small
        .cleanup_expired(BASE_TIME + 7 * DAY_SECONDS + 1)
        .await
        .unwrap();
    assert_eq!(removed.removed_entries, 8);
    let free_pages = scalar_i64(&small, "PRAGMA freelist_count").await;
    let page_size = scalar_i64(&small, "PRAGMA page_size").await;
    let free_bytes = u64::try_from(free_pages)
        .unwrap()
        .saturating_mul(u64::try_from(page_size).unwrap());
    assert!(
        free_pages > 0,
        "small cleanup leaves free pages below threshold"
    );
    assert!(free_bytes <= policy.incremental_vacuum_threshold_bytes);
    let small_pages_before = scalar_i64(&small, "PRAGMA page_count").await;
    assert_eq!(small.purge_all_cache().await.unwrap().removed_entries, 0);
    let small_pages_after = scalar_i64(&small, "PRAGMA page_count").await;
    assert!(
        small_pages_after < small_pages_before,
        "full vacuum truncates the database ({small_pages_before} -> {small_pages_after})"
    );
    assert_eq!(
        scalar_i64(&small, "PRAGMA freelist_count").await,
        0,
        "full vacuum runs on clear cache"
    );
}

#[tokio::test]
async fn sqlite_full_fails_rolls_back_and_connection_stays_usable() {
    let store = opened_memory();
    let playlist = store.create_playlist("Kept").await.unwrap();
    store.set_setting("theme", "dark").await.unwrap();
    assert!(
        store
            .put_metadata(&cache_entry(
                "deezer",
                CacheEntityKind::Track,
                "kept",
                BASE_TIME,
                32
            ))
            .await
            .unwrap()
    );
    let page_count = scalar_i64(&store, "PRAGMA page_count").await;
    store
        .with_connection(move |connection| {
            connection
                .pragma_update(None, "max_page_count", page_count)
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();

    let big_value = "x".repeat(200_000);
    let setting_error = store.set_setting("too-big", &big_value).await.unwrap_err();
    assert_disk_full(&setting_error);

    let big_cache = CacheEntry {
        provider_id: "fake".to_owned(),
        kind: CacheEntityKind::Track,
        entity_id: "too-big".to_owned(),
        payload_json: cache_payload(CachePolicy::standard().max_entry_bytes),
        fetched_at: BASE_TIME,
    };
    let cache_error = store.put_metadata(&big_cache).await.unwrap_err();
    assert_disk_full(&cache_error);

    assert_eq!(store.get_setting("too-big").await.unwrap(), None);
    assert!(
        store
            .get_metadata("fake", CacheEntityKind::Track, "too-big", BASE_TIME)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("dark".to_owned())
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Track, "kept", BASE_TIME)
            .await
            .unwrap()
            .is_some()
    );
    let listed = store.list_playlists().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, playlist.id);

    store
        .with_connection(|connection| {
            connection
                .pragma_update(None, "max_page_count", 1_000_000_000_i64)
                .map_err(StoreError::backend)?;
            Ok(())
        })
        .await
        .unwrap();
    store.set_setting("too-big", "now-works").await.unwrap();
    assert_eq!(
        store.get_setting("too-big").await.unwrap(),
        Some("now-works".to_owned())
    );
    assert!(store.put_metadata(&big_cache).await.unwrap());
    assert!(
        store
            .get_metadata("fake", CacheEntityKind::Track, "too-big", BASE_TIME)
            .await
            .unwrap()
            .is_some()
    );
}

fn seed_populated_v2_database(
    path: &Path,
    folder: &LibraryFolder,
    track: &IndexedTrack,
    document: &str,
) {
    {
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(include_str!("migrations/0001_initial.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("migrations/0002_local_library.sql"))
            .unwrap();
        connection
            .execute_batch("PRAGMA user_version = 2;")
            .unwrap();
        connection
            .execute(
                "INSERT INTO local_playlists (id, name, created_at, updated_at) \
                 VALUES ('legacy', 'Legacy', 1, 1)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO local_playlist_tracks (playlist_id, track_id, position) \
                 VALUES ('legacy', 't1', 0)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO queue_snapshot (id, document, updated_at) VALUES (1, ?1, 1)",
                [document],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO library_folders (id, bookmark, display_path, added_at) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    folder.id.as_str(),
                    folder.bookmark.as_slice(),
                    folder.display_path.as_str(),
                    folder.added_at
                ],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO library_tracks (id, folder_id, relative_path, title, artist, \
                 album, track_number, disc_number, year, genre, duration_ms, codec, \
                 sample_rate_hz, bit_depth, channels, file_size, modified_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, \
                 ?15, ?16, ?17)",
                params![
                    track.id.as_str(),
                    track.folder_id.as_str(),
                    track.relative_path.as_str(),
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_deref(),
                    track.track_number.map(i64::from),
                    track.disc_number.map(i64::from),
                    track.year.map(i64::from),
                    track.genre.as_deref(),
                    track.duration_ms.map(|value| i64::try_from(value).unwrap()),
                    track.codec.as_str(),
                    track.sample_rate_hz.map(i64::from),
                    track.bit_depth.map(i64::from),
                    track.channels.map(i64::from),
                    i64::try_from(track.file_size).unwrap(),
                    track.modified_at
                ],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO local_favourites (track_id, added_at) VALUES ('t1', 1)",
                [],
            )
            .unwrap();
    }
}

#[tokio::test]
async fn v2_database_migrates_to_v3_preserving_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(DATABASE_FILE_NAME);
    let snapshot = sample_snapshot();
    let document = serde_json::to_string(&snapshot).unwrap();
    let folder = LibraryFolder {
        id: "f-legacy".to_owned(),
        bookmark: vec![1, 2],
        display_path: "/Music/Legacy".to_owned(),
        added_at: 10,
    };
    let track = sample_indexed("t1", "f-legacy", "track.flac");
    seed_populated_v2_database(&path, &folder, &track, &document);

    let opened = SqliteStore::open(&path).unwrap();
    assert!(opened.quarantined.is_none());
    let store = opened.store;
    assert_eq!(
        scalar_i64(&store, "PRAGMA user_version").await,
        i64::from(SCHEMA_VERSION)
    );
    assert_eq!(pragma_value(&store, "auto_vacuum").await, "2");
    assert_eq!(
        table_names(&store).await,
        [
            "library_folders",
            "library_tracks",
            "local_favourites",
            "local_playlist_tracks",
            "local_playlists",
            "metadata_cache",
            "queue_snapshot",
            "settings",
        ]
    );
    let playlists = store.list_playlists().await.unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].id, PlaylistId::new("legacy"));
    assert_eq!(playlists[0].title, "Legacy");
    assert_eq!(playlists[0].track_count, Some(1));
    assert_eq!(
        store.playlist_track_ids(&playlists[0].id).await.unwrap(),
        [TrackId::new("t1")]
    );
    assert_eq!(store.load_queue_snapshot().await.unwrap(), Some(snapshot));
    assert_eq!(store.list_folders().await.unwrap(), vec![folder]);
    assert_eq!(store.list_tracks().await.unwrap(), vec![track]);
    assert_eq!(
        store.list_local_favourites().await.unwrap(),
        [TrackId::new("t1")]
    );
    assert_eq!(
        store.cache_stats().await.unwrap(),
        deezly_domain::store::CacheStats::default()
    );
    assert_eq!(store.get_setting("theme").await.unwrap(), None);
    store.set_setting("theme", "dark").await.unwrap();
    assert_eq!(
        store.get_setting("theme").await.unwrap(),
        Some("dark".to_owned())
    );
    assert!(
        store
            .put_metadata(&cache_entry(
                "deezer",
                CacheEntityKind::Artist,
                "a1",
                BASE_TIME,
                24
            ))
            .await
            .unwrap()
    );
    assert!(
        store
            .get_metadata("deezer", CacheEntityKind::Artist, "a1", BASE_TIME)
            .await
            .unwrap()
            .is_some()
    );
}

#[test]
fn default_database_path_targets_application_support_directory() {
    let path = SqliteStore::default_database_path().unwrap();
    assert!(path.ends_with(Path::new(APP_DIR_NAME).join(DATABASE_FILE_NAME)));
}
