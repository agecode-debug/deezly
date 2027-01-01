//! Session expiry and sign-out orchestration tests (REQ-601, REQ-604, TM-20).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests use synthetic fixtures and mock handles in end-to-end scenarios"
)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use deezly_app::providers::registered_providers;
use deezly_app::session::{SessionAction, SessionService, SignOutError};
use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::error::ProviderErrorKind;
use deezly_domain::ids::{ProviderId, TrackId};
use deezly_domain::model::RepeatMode;
use deezly_domain::provider::MusicProvider;
use deezly_domain::snapshot::{QUEUE_SNAPSHOT_VERSION, QueueItem, QueueSnapshot};
use deezly_domain::store::{
    IndexedTrack, LibraryFolder, LibraryIndex, LocalFavouritesStore, LocalPlaylistStore,
    QueueSnapshotStore,
};
use deezly_keychain::MemoryCredentialStore;
use deezly_store::SqliteStore;
use support::{TestHarness, credential_key};
use tokio_util::sync::CancellationToken;

fn other_key() -> CredentialKey {
    CredentialKey::new(ProviderId::new("other"), CredentialKind::SessionCookie)
}

#[tokio::test]
async fn expired_session_clears_credential_prompts_once_and_never_retries() {
    let harness = TestHarness::new(4096);
    let opened = SqliteStore::open_in_memory().unwrap();
    let store = opened.store;
    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let credentials = harness.credential_store();
    let registry =
        registered_providers(index, Arc::clone(&credentials), harness.config.clone()).unwrap();
    let provider = registry.deezer();
    let cancel = CancellationToken::new();

    let account = provider.account(&cancel).await.unwrap();
    assert_eq!(account.id, "4242");
    assert!(provider.is_authenticated());
    assert!(
        harness
            .credentials
            .load(&credential_key())
            .unwrap()
            .is_some()
    );

    harness
        .state
        .expire_page_profile
        .store(true, Ordering::SeqCst);
    let error = provider.account_playlists(None, &cancel).await.unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert!(!provider.is_authenticated());
    assert_eq!(harness.state.page_profile_calls.load(Ordering::SeqCst), 1);
    let gateway_calls_after_failure = harness.state.gateway_calls.load(Ordering::SeqCst);

    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(Arc::clone(&credentials), queue);
    let action = service.on_provider_error(provider, &error).unwrap();
    assert_eq!(
        action,
        SessionAction::SignInRequired {
            credential_deleted: true,
            prompt: true,
        }
    );
    assert!(
        harness
            .credentials
            .load(&credential_key())
            .unwrap()
            .is_none()
    );
    assert_eq!(
        harness.state.gateway_calls.load(Ordering::SeqCst),
        gateway_calls_after_failure,
        "handling the error must not retry the failed request"
    );

    let second = service.on_provider_error(provider, &error).unwrap();
    assert_eq!(
        second,
        SessionAction::SignInRequired {
            credential_deleted: true,
            prompt: false,
        }
    );
    service.mark_signed_in();
    let after_new_sign_in = service.on_provider_error(provider, &error).unwrap();
    assert_eq!(
        after_new_sign_in,
        SessionAction::SignInRequired {
            credential_deleted: true,
            prompt: true,
        }
    );
}

#[tokio::test]
async fn public_catalogue_401_prompts_sign_in_but_keeps_session_and_credential() {
    let harness = TestHarness::new(4096);
    let opened = SqliteStore::open_in_memory().unwrap();
    let store = opened.store;
    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let credentials = harness.credential_store();
    let registry =
        registered_providers(index, Arc::clone(&credentials), harness.config.clone()).unwrap();
    let provider = registry.deezer();
    let cancel = CancellationToken::new();

    provider.account(&cancel).await.unwrap();
    assert!(provider.is_authenticated());
    harness.state.expire_search.store(true, Ordering::SeqCst);
    let error = provider
        .search("synthetic", None, &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert!(provider.is_authenticated());
    assert_eq!(harness.state.public_search_calls.load(Ordering::SeqCst), 1);
    let gateway_calls = harness.state.gateway_calls.load(Ordering::SeqCst);

    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(Arc::clone(&credentials), queue);
    let action = service.on_provider_error(provider, &error).unwrap();
    assert_eq!(
        action,
        SessionAction::SignInRequired {
            credential_deleted: false,
            prompt: true,
        }
    );
    assert!(provider.is_authenticated());
    assert!(
        harness
            .credentials
            .load(&credential_key())
            .unwrap()
            .is_some()
    );
    assert_eq!(
        harness.state.gateway_calls.load(Ordering::SeqCst),
        gateway_calls
    );
    assert_eq!(harness.state.public_search_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn public_401_does_not_consume_the_next_real_expiry_prompt() {
    let harness = TestHarness::new(4096);
    let opened = SqliteStore::open_in_memory().unwrap();
    let store = opened.store;
    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let credentials = harness.credential_store();
    let registry =
        registered_providers(index, Arc::clone(&credentials), harness.config.clone()).unwrap();
    let provider = registry.deezer();
    let cancel = CancellationToken::new();

    provider.account(&cancel).await.unwrap();
    harness.state.expire_search.store(true, Ordering::SeqCst);
    let public_error = provider
        .search("synthetic", None, &cancel)
        .await
        .unwrap_err();
    assert_eq!(public_error.kind(), ProviderErrorKind::AuthExpired);
    assert!(provider.is_authenticated());

    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(Arc::clone(&credentials), queue);
    let public_action = service.on_provider_error(provider, &public_error).unwrap();
    assert_eq!(
        public_action,
        SessionAction::SignInRequired {
            credential_deleted: false,
            prompt: true,
        }
    );
    assert!(
        harness
            .credentials
            .load(&credential_key())
            .unwrap()
            .is_some()
    );

    harness
        .state
        .expire_page_profile
        .store(true, Ordering::SeqCst);
    let expiry = provider.account_playlists(None, &cancel).await.unwrap_err();
    assert_eq!(expiry.kind(), ProviderErrorKind::AuthExpired);
    assert!(!provider.is_authenticated());
    let real_action = service.on_provider_error(provider, &expiry).unwrap();
    assert_eq!(
        real_action,
        SessionAction::SignInRequired {
            credential_deleted: true,
            prompt: true,
        }
    );
    assert!(
        harness
            .credentials
            .load(&credential_key())
            .unwrap()
            .is_none()
    );
    let next = service.on_provider_error(provider, &expiry).unwrap();
    assert_eq!(
        next,
        SessionAction::SignInRequired {
            credential_deleted: true,
            prompt: false,
        }
    );
}

struct FailingCredentialStore {
    delete_calls: AtomicUsize,
}

impl CredentialStore for FailingCredentialStore {
    fn store(&self, _key: &CredentialKey, _secret: &SecretBytes) -> Result<(), CredentialError> {
        Ok(())
    }

    fn load(&self, _key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError> {
        Ok(None)
    }

    fn delete(&self, _key: &CredentialKey) -> Result<(), CredentialError> {
        Ok(())
    }

    fn delete_provider(&self, _provider: &ProviderId) -> Result<(), CredentialError> {
        self.delete_calls.fetch_add(1, Ordering::SeqCst);
        Err(CredentialError::denied(std::io::Error::other(
            "synthetic credential failure",
        )))
    }
}

#[tokio::test]
async fn sign_out_attempts_queue_cleanup_when_credential_deletion_fails() {
    let opened = SqliteStore::open_in_memory().unwrap();
    let store = opened.store;
    let credentials = Arc::new(FailingCredentialStore {
        delete_calls: AtomicUsize::new(0),
    });
    let credential_store: Arc<dyn CredentialStore> = Arc::clone(&credentials) as _;
    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let registry = registered_providers(
        index,
        Arc::clone(&credential_store),
        deezly_provider_deezer::DeezerConfig::default(),
    )
    .unwrap();
    let snapshot = QueueSnapshot {
        version: QUEUE_SNAPSHOT_VERSION,
        items: vec![QueueItem {
            provider_id: "deezer".to_owned(),
            track_id: TrackId::new("3135556"),
            title: "Deezer Song".to_owned(),
            artist: "Deezer Artist".to_owned(),
        }],
        current_index: Some(0),
        position_ms: 1_000,
        shuffle: false,
        repeat: RepeatMode::Off,
    };
    store.save_queue_snapshot(&snapshot).await.unwrap();
    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(credential_store, queue);

    let error = service.sign_out(registry.deezer()).await.unwrap_err();
    assert!(matches!(error, SignOutError::Credential(_)));
    assert_eq!(credentials.delete_calls.load(Ordering::SeqCst), 1);
    assert!(store.load_queue_snapshot().await.unwrap().is_none());
}

fn local_track() -> IndexedTrack {
    IndexedTrack {
        id: TrackId::new("local-track-1"),
        folder_id: "local-folder-1".to_owned(),
        relative_path: "song.wav".to_owned(),
        title: "Local Song".to_owned(),
        artist: "Local Artist".to_owned(),
        album: None,
        track_number: None,
        disc_number: None,
        year: None,
        genre: None,
        duration_ms: Some(1_000),
        codec: "wav".to_owned(),
        sample_rate_hz: Some(44_100),
        bit_depth: Some(16),
        channels: Some(1),
        file_size: 1_024,
        modified_at: 1,
    }
}

#[tokio::test]
async fn sign_out_clears_credential_queue_entries_and_keeps_local_data() {
    let directory = tempfile::tempdir().unwrap();
    let app_dir = directory.path().join("app.deezly.music");
    std::fs::create_dir_all(&app_dir).unwrap();
    let store = SqliteStore::open(app_dir.join("deezly.db")).unwrap().store;

    let credentials = Arc::new(MemoryCredentialStore::new());
    credentials
        .store(
            &credential_key(),
            &SecretBytes::new(b"synthetic-arl-value".to_vec()),
        )
        .unwrap();
    credentials
        .store(
            &other_key(),
            &SecretBytes::new(b"synthetic-other-credential".to_vec()),
        )
        .unwrap();
    let credential_store: Arc<dyn CredentialStore> = Arc::clone(&credentials) as _;

    let playlist = store.create_playlist("Local mix").await.unwrap();
    let local_id = TrackId::new("local-track-1");
    store.add_track(&playlist.id, &local_id).await.unwrap();
    store.set_local_favourite(&local_id, true).await.unwrap();
    store
        .upsert_folder(&LibraryFolder {
            id: "local-folder-1".to_owned(),
            bookmark: Vec::new(),
            display_path: "/tmp/music".to_owned(),
            added_at: 1,
        })
        .await
        .unwrap();
    store
        .replace_folder_tracks("local-folder-1", &[local_track()])
        .await
        .unwrap();

    let snapshot = QueueSnapshot {
        version: QUEUE_SNAPSHOT_VERSION,
        items: vec![
            QueueItem {
                provider_id: "local".to_owned(),
                track_id: local_id.clone(),
                title: "Local Song".to_owned(),
                artist: "Local Artist".to_owned(),
            },
            QueueItem {
                provider_id: "deezer".to_owned(),
                track_id: TrackId::new("3135556"),
                title: "Deezer Song".to_owned(),
                artist: "Deezer Artist".to_owned(),
            },
            QueueItem {
                provider_id: "fake".to_owned(),
                track_id: TrackId::new("fake-track-1"),
                title: "Fake Song".to_owned(),
                artist: "Fake Artist".to_owned(),
            },
        ],
        current_index: Some(1),
        position_ms: 42_000,
        shuffle: true,
        repeat: RepeatMode::All,
    };
    store.save_queue_snapshot(&snapshot).await.unwrap();

    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let registry = registered_providers(
        index,
        Arc::clone(&credential_store),
        deezly_provider_deezer::DeezerConfig::default(),
    )
    .unwrap();
    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(Arc::clone(&credential_store), queue);

    service.sign_out(registry.deezer()).await.unwrap();

    assert!(credentials.load(&credential_key()).unwrap().is_none());
    assert!(credentials.load(&other_key()).unwrap().is_some());
    assert!(!registry.deezer().is_authenticated());

    let cleaned = store.load_queue_snapshot().await.unwrap().unwrap();
    let providers: Vec<&str> = cleaned
        .items
        .iter()
        .map(|item| item.provider_id.as_str())
        .collect();
    assert_eq!(providers, ["local", "fake"]);
    assert_eq!(cleaned.current_index, None);
    assert_eq!(cleaned.position_ms, 0);
    assert!(cleaned.shuffle);
    assert_eq!(cleaned.repeat, RepeatMode::All);
    assert!(cleaned.validate().is_ok());

    let playlists = store.list_playlists().await.unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].title, "Local mix");
    assert_eq!(
        store.playlist_track_ids(&playlist.id).await.unwrap(),
        vec![local_id.clone()]
    );
    assert_eq!(store.list_local_favourites().await.unwrap(), vec![local_id]);
    assert_eq!(store.list_folders().await.unwrap().len(), 1);
    assert_eq!(
        store.list_tracks().await.unwrap()[0].id,
        TrackId::new("local-track-1")
    );

    let only_deezer = QueueSnapshot {
        version: QUEUE_SNAPSHOT_VERSION,
        items: vec![QueueItem {
            provider_id: "deezer".to_owned(),
            track_id: TrackId::new("3135556"),
            title: "Deezer Song".to_owned(),
            artist: "Deezer Artist".to_owned(),
        }],
        current_index: Some(0),
        position_ms: 1_000,
        shuffle: false,
        repeat: RepeatMode::Off,
    };
    store.save_queue_snapshot(&only_deezer).await.unwrap();
    let queue: Arc<dyn QueueSnapshotStore> = Arc::new(store.clone());
    let service = SessionService::new(Arc::clone(&credential_store), queue);
    service.sign_out(registry.deezer()).await.unwrap();
    assert!(store.load_queue_snapshot().await.unwrap().is_none());
}
