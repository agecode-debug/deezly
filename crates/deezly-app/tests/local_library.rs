//! Local provider wired to a tempfile store, and local favourites through the
//! store port (REQ-204, REQ-404, M3 increment 6).

#![allow(
    clippy::unwrap_used,
    reason = "integration test writes a synthetic WAV fixture and opens a tempfile store"
)]

use std::path::Path;
use std::sync::Arc;

use deezly_app::library::LocalFavouritesService;
use deezly_app::providers::registered_providers;
use deezly_domain::credential::CredentialStore;
use deezly_domain::store::{LibraryIndex, LocalFavouritesStore};
use deezly_keychain::MemoryCredentialStore;
use deezly_provider_deezer::DeezerConfig;
use deezly_store::SqliteStore;
use tokio_util::sync::CancellationToken;

fn write_test_wav(path: &Path) {
    let sample_rate = 44_100_u32;
    let samples: Vec<i16> = (0..2_205)
        .map(|index| if (index / 20) % 2 == 0 { 3_000 } else { -3_000 })
        .collect();
    let data_len = u32::try_from(samples.len() * 2).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in &samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

#[tokio::test]
async fn local_provider_uses_tempfile_store_and_local_favourites_service() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    let wav = music.join("sample.wav");
    write_test_wav(&wav);
    let app_dir = directory.path().join("app.deezly.music");
    std::fs::create_dir_all(&app_dir).unwrap();
    let store = SqliteStore::open(app_dir.join("deezly.db")).unwrap().store;

    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let credentials: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::new());
    let registry = registered_providers(index, credentials, DeezerConfig::default()).unwrap();
    let cancel = CancellationToken::new();

    let report = registry.local().scan_folder(&music, &cancel).await.unwrap();
    assert_eq!(report.indexed_tracks, 1);
    assert_eq!(report.skipped_entries, 0);
    let indexed = store.list_tracks().await.unwrap();
    assert_eq!(indexed.len(), 1);
    let track_id = indexed[0].id.clone();
    assert_eq!(indexed[0].title, "sample");
    assert_eq!(indexed[0].codec, "wav");

    let local = registry.entry("local").unwrap();
    let track = local.provider.track(&track_id, &cancel).await.unwrap();
    assert_eq!(track.id, track_id);
    let page = local
        .provider
        .search("sample", None, &cancel)
        .await
        .unwrap();
    assert!(
        page.items.iter().any(|item| matches!(
            item,
            deezly_domain::model::SearchItem::Track(found) if found.id == track_id
        )),
        "local search should return the indexed track"
    );
    let mut source = local
        .provider
        .resolve_audio(&track_id, Some("local-original"), &cancel)
        .await
        .unwrap();
    let bytes = source.read_range(0, 1_000_000, &cancel).await.unwrap();
    assert_eq!(bytes, std::fs::read(&wav).unwrap());

    let favourite_store: Arc<dyn LocalFavouritesStore> = Arc::new(store.clone());
    let favourites = LocalFavouritesService::new(favourite_store);
    assert!(!favourites.is_favourite(&track_id).await.unwrap());
    favourites.set_favourite(&track_id, true).await.unwrap();
    assert!(favourites.is_favourite(&track_id).await.unwrap());
    assert_eq!(favourites.list().await.unwrap(), vec![track_id.clone()]);
    favourites.set_favourite(&track_id, false).await.unwrap();
    assert_eq!(favourites.list().await.unwrap().len(), 0);
    assert_eq!(store.list_local_favourites().await.unwrap().len(), 0);
}
