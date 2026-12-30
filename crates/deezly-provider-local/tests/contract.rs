//! Shared provider contract suite run against the file-backed local provider
//! (REQ-202, REQ-204).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers set up the fixture index on temporary files"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deezly_domain::ids::PlaylistId;
use deezly_domain::model::SearchItem;
use deezly_domain::page::Cursor;
use deezly_domain::provider::MusicProvider;
use deezly_domain::store::{IndexedTrack, LibraryFolder, LibraryIndex, StoreError};
use deezly_provider_contract::{ContractFixtures, run_contract};
use deezly_provider_local::{LocalProvider, QUALITY_ID};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct TestIndex {
    folders: Mutex<Vec<LibraryFolder>>,
    tracks: Mutex<Vec<IndexedTrack>>,
}

#[async_trait]
impl LibraryIndex for TestIndex {
    async fn list_folders(&self) -> Result<Vec<LibraryFolder>, StoreError> {
        Ok(self.folders.lock().unwrap().clone())
    }

    async fn upsert_folder(&self, folder: &LibraryFolder) -> Result<(), StoreError> {
        {
            let mut folders = self.folders.lock().unwrap();
            if let Some(existing) = folders.iter_mut().find(|existing| existing.id == folder.id) {
                existing.bookmark.clone_from(&folder.bookmark);
                existing.display_path.clone_from(&folder.display_path);
            } else {
                folders.push(folder.clone());
            }
        }
        Ok(())
    }

    async fn remove_folder(&self, folder_id: &str) -> Result<(), StoreError> {
        {
            let mut folders = self.folders.lock().unwrap();
            let Some(position) = folders.iter().position(|folder| folder.id == folder_id) else {
                return Err(StoreError::NotFound(format!("library folder {folder_id}")));
            };
            folders.remove(position);
        }
        self.tracks
            .lock()
            .unwrap()
            .retain(|track| track.folder_id != folder_id);
        Ok(())
    }

    async fn replace_folder_tracks(
        &self,
        folder_id: &str,
        tracks: &[IndexedTrack],
    ) -> Result<(), StoreError> {
        let known = self
            .folders
            .lock()
            .unwrap()
            .iter()
            .any(|folder| folder.id == folder_id);
        if !known {
            return Err(StoreError::NotFound(format!("library folder {folder_id}")));
        }
        {
            let mut stored = self.tracks.lock().unwrap();
            stored.retain(|track| track.folder_id != folder_id);
            stored.extend(tracks.iter().cloned());
        }
        Ok(())
    }

    async fn list_tracks(&self) -> Result<Vec<IndexedTrack>, StoreError> {
        Ok(self.tracks.lock().unwrap().clone())
    }
}

fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn copy_tree(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
}

async fn derive_fixtures(provider: &LocalProvider) -> ContractFixtures {
    let cancel = CancellationToken::new();
    let mut cursor: Option<Cursor> = None;
    let mut track_id = None;
    let mut album_id = None;
    let mut artist_id = None;
    loop {
        let page = provider.search("fixture", cursor, &cancel).await.unwrap();
        for item in page.items {
            match item {
                SearchItem::Track(track) if track_id.is_none() => track_id = Some(track.id),
                SearchItem::Album(album) if album_id.is_none() => album_id = Some(album.id),
                SearchItem::Artist(artist) if artist_id.is_none() => artist_id = Some(artist.id),
                _ => {}
            }
        }
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    ContractFixtures {
        search_query: "fixture".to_owned(),
        track_id: track_id.unwrap(),
        album_id: album_id.unwrap(),
        artist_id: artist_id.unwrap(),
        playlist_id: PlaylistId::new("local-playlist-fixture"),
        quality_id: QUALITY_ID.to_owned(),
    }
}

#[tokio::test]
async fn local_provider_passes_the_shared_contract() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    copy_tree(&fixtures_root(), &root);
    let index = Arc::new(TestIndex::default());
    let provider = LocalProvider::new(index.clone());
    let report = provider
        .scan_folder(&root, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.indexed_tracks, 6);
    assert_eq!(report.skipped_entries, 4);
    let fixtures = derive_fixtures(&provider).await;
    run_contract(&provider, &fixtures).await.unwrap();
}
