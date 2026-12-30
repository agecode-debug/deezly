use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use deezly_domain::ids::{PlaylistId, TrackId};
use deezly_domain::model::RepeatMode;
use deezly_domain::playlist::PlaylistRuleError;
use deezly_domain::snapshot::{QUEUE_SNAPSHOT_VERSION, QueueItem, QueueSnapshot, SnapshotError};
use deezly_domain::store::{
    IndexedTrack, LibraryFolder, LibraryIndex, LocalFavouritesStore, LocalPlaylistStore,
    QueueSnapshotStore, StoreError,
};
use rusqlite::Connection;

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
            "queue_snapshot",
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
            "queue_snapshot",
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
            .execute_batch("CREATE TABLE marker (value TEXT); PRAGMA user_version = 3;")
            .unwrap();
    }
    let bytes_before = fs::read(&path).unwrap();

    let error = SqliteStore::open(&path).unwrap_err();
    assert!(matches!(
        error,
        StoreError::NewerSchema {
            found: 3,
            supported: 2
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
async fn v1_database_migrates_to_v2_preserving_data() {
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
            "queue_snapshot",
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

#[test]
fn default_database_path_targets_application_support_directory() {
    let path = SqliteStore::default_database_path().unwrap();
    assert!(path.ends_with(Path::new(APP_DIR_NAME).join(DATABASE_FILE_NAME)));
}
