//! Application core integration tests: actor startup, restore, persistence,
//! playback orchestration, cancellation, cache, sign-out and measurement.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::missing_const_for_fn,
    clippy::needless_pass_by_value,
    clippy::unnecessary_literal_bound,
    clippy::future_not_send,
    reason = "integration tests use synthetic fixtures, mock providers and handles in end-to-end scenarios"
)]

mod app_support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use app_support::{
    CountNotifier, MemoryQueueStore, TONE_WAV, TestClock, TestOutputFactory, ToggleOutputFactory,
    config, item_with_title, local_setup, queue_snapshot, render_ready, simple_config, wait_event,
    wait_ready, wait_until,
};
use async_trait::async_trait;
use deezly_app::cache::CACHE_LAST_CLEANUP_KEY;
use deezly_app::clock::Clock;
use deezly_app::core::{AppCore, BrowseRequest, BrowseResult, Command, Event, EventReceiver};
use deezly_app::measure::FrameStats;
use deezly_app::measure::Measurement;
use deezly_app::presentation::ERROR_KEY_STORE;
use deezly_app::providers::{ProviderEntry, registered_providers};
use deezly_audio::OutputEvent;
use deezly_domain::credential::{CredentialKey, CredentialKind, CredentialStore, SecretBytes};
use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, ProviderId, TrackId};
use deezly_domain::model::{Account, Album, Artist, Playlist, SearchItem, Track};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::playback::PlaybackState;
use deezly_domain::provider::{AudioReader, AudioSource, MusicProvider};
use deezly_domain::snapshot::QueueItem;
use deezly_domain::store::{
    CacheEntityKind, CacheEntry, LibraryIndex, MetadataCache, QueueSnapshotStore, SettingsStore,
};
use deezly_keychain::MemoryCredentialStore;
use deezly_provider_deezer::DeezerConfig;
use deezly_provider_fake::FakeProvider;
use deezly_store::SqliteStore;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

fn disabled_measurement(logs_dir: &std::path::Path) -> Measurement {
    Measurement::with_writer(false, logs_dir, Box::new(std::io::sink()))
}

fn empty_registry_placeholder() -> deezly_app::providers::ProviderRegistry {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap().store);
    let credentials = Arc::new(MemoryCredentialStore::new());
    registered_providers(
        store as Arc<dyn LibraryIndex>,
        credentials as Arc<dyn CredentialStore>,
        DeezerConfig::default(),
    )
    .unwrap()
}

async fn wait_ready_no_timeout(receiver: &mut EventReceiver) -> Vec<Event> {
    let mut before = Vec::new();
    loop {
        let Some(event) = receiver.recv().await else {
            panic!("event channel closed before Ready");
        };
        if event == Event::Ready {
            return before;
        }
        before.push(event);
    }
}

#[tokio::test]
async fn startup_emits_ready_defaults_and_creates_no_measurement_file() {
    let setup = local_setup().await;
    let logs = setup.dir.path().join("logs");
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        disabled_measurement(&logs),
        Arc::clone(&notifier) as Arc<dyn deezly_app::core::Notifier>,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let view = handle.view_model();
    assert!(view.ready);
    assert_eq!(view.playback_state, PlaybackState::Stopped);
    assert_eq!(view.queue.len(), 0);
    assert!((view.volume - 0.8).abs() < f32::EPSILON);
    assert_eq!(view.settings.theme, "system");
    assert!(!handle.measurement_enabled());
    assert!(notifier.count() > 0);
    assert!(!logs.exists(), "disabled measurement must not create files");
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn commands_never_block_while_playback_resolves() {
    let setup = local_setup().await;
    let store = Arc::clone(&setup.store);
    let credentials = Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>;
    let registry = setup
        .registry
        .with_entry(ProviderEntry::new(Arc::new(SlowResolveProvider::new())));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &store,
        credentials,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let item = QueueItem {
        provider_id: "slow".to_owned(),
        track_id: TrackId::new("slow-1"),
        title: "Slow".to_owned(),
        artist: "Test".to_owned(),
    };
    handle.try_send(Command::QueuePlayItem(item)).unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { .. })
    })
    .await;
    let started = std::time::Instant::now();
    for index in 0..10 {
        handle
            .try_send(Command::QueueAdd(item_with_title(
                &QueueItem {
                    provider_id: "local".to_owned(),
                    track_id: TrackId::new("x"),
                    title: "X".to_owned(),
                    artist: "Y".to_owned(),
                },
                &format!("extra-{index}"),
            )))
            .unwrap();
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(100),
        "try_send blocked: {elapsed:?}"
    );
    for _ in 0..10 {
        wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    }
    assert_eq!(handle.view_model().queue.len(), 11);
    assert_eq!(handle.view_model().playback_state, PlaybackState::Playing);
    assert!(handle.view_model().error.is_none());
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn startup_cache_cleanup_runs_at_most_once_per_day() {
    let setup = local_setup().await;
    let store = Arc::clone(&setup.store);
    let now = 2_000_000_000_i64;
    let stale = i64::try_from(
        deezly_domain::store::CachePolicy::standard()
            .stale_window
            .as_secs(),
    )
    .unwrap();
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    store
        .put_metadata(&CacheEntry {
            provider_id: "deezer".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "t-old".to_owned(),
            payload_json: "{\"a\":1}".to_owned(),
            fetched_at: now - stale - 100,
        })
        .await
        .unwrap();
    let clock = Arc::new(TestClock::new(now));
    let cfg = config(
        setup.registry,
        &store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Arc::clone(&clock) as Arc<dyn deezly_app::clock::Clock>,
        Measurement::disabled(),
        Arc::clone(&notifier) as Arc<dyn deezly_app::core::Notifier>,
        Arc::clone(&store) as Arc<dyn QueueSnapshotStore>,
    );
    let (handle, mut events) = AppCore::spawn(cfg).unwrap();
    wait_ready(&mut events).await;
    assert_eq!(store.cache_stats().await.unwrap().entries, 0);
    assert_eq!(
        store.get_setting(CACHE_LAST_CLEANUP_KEY).await.unwrap(),
        Some(now.to_string())
    );
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
    store
        .put_metadata(&CacheEntry {
            provider_id: "deezer".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "t-still-old".to_owned(),
            payload_json: "{\"a\":2}".to_owned(),
            fetched_at: now - stale - 100,
        })
        .await
        .unwrap();
    let registry = empty_registry_placeholder();
    let second = AppCore::spawn(config(
        registry,
        &store,
        Arc::new(MemoryCredentialStore::new()) as Arc<dyn CredentialStore>,
        output,
        clock,
        Measurement::disabled(),
        notifier,
        Arc::clone(&store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    let (handle2, mut events2) = second;
    wait_ready(&mut events2).await;
    assert_eq!(
        store.cache_stats().await.unwrap().entries,
        1,
        "daily cleanup must be skipped within the same day"
    );
    handle2.send(Command::Quit).await.unwrap();
    wait_event(&mut events2, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn restores_queue_and_position_and_drops_unavailable_provider() {
    let setup = local_setup().await;
    let local_item = item_with_title(&setup.items[0], "Tone");
    let deezer_item = QueueItem {
        provider_id: "uninstalled".to_owned(),
        track_id: TrackId::new("remote-1"),
        title: "Remote".to_owned(),
        artist: "Artist".to_owned(),
    };
    let queue_store = Arc::new(MemoryQueueStore::with_snapshot(queue_snapshot(
        vec![deezer_item, local_item.clone()],
        Some(1),
        1500,
    )));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    let before = wait_ready(&mut events).await;
    assert!(before.contains(&Event::QueueRestored {
        unavailable_removed: 1
    }));
    let view = handle.view_model();
    assert_eq!(view.queue.len(), 1);
    assert_eq!(view.queue[0].title, "Tone");
    assert_eq!(view.current_index, Some(0));
    assert_eq!(view.position_ms, 1500);
    assert_eq!(view.playback_state, PlaybackState::Paused);
    let saved = queue_store.saved_snapshot().unwrap();
    assert_eq!(saved.items.len(), 1);
    assert_eq!(saved.position_ms, 1500);
    assert_eq!(saved.current_index, Some(0));
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn restoring_unavailable_current_resets_position_and_selects_first() {
    let setup = local_setup().await;
    let local_item = item_with_title(&setup.items[0], "Tone");
    let deezer_item = QueueItem {
        provider_id: "gone".to_owned(),
        track_id: TrackId::new("missing"),
        title: "Missing".to_owned(),
        artist: "Nobody".to_owned(),
    };
    let queue_store = Arc::new(MemoryQueueStore::with_snapshot(queue_snapshot(
        vec![deezer_item, local_item],
        Some(0),
        2000,
    )));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    let before = wait_ready(&mut events).await;
    assert!(before.contains(&Event::QueueRestored {
        unavailable_removed: 1
    }));
    let view = handle.view_model();
    assert_eq!(view.queue.len(), 1);
    assert_eq!(view.current_index, Some(0));
    assert_eq!(view.position_ms, 0);
    assert_eq!(view.playback_state, PlaybackState::Paused);
    let saved = queue_store.saved_snapshot().unwrap();
    assert_eq!(saved.position_ms, 0);
    assert_eq!(saved.current_index, Some(0));
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn corrupt_store_startup_is_quarantined_without_crash() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path().join("app.deezly.music");
    std::fs::create_dir_all(&app_dir).unwrap();
    let database = app_dir.join("deezly.db");
    std::fs::write(&database, b"this is not a sqlite database").unwrap();
    let opened = SqliteStore::open(&database).unwrap();
    assert!(opened.quarantined.is_some());
    let store = Arc::new(opened.store);
    let credentials = Arc::new(MemoryCredentialStore::new());
    let registry = registered_providers(
        Arc::clone(&store) as Arc<dyn LibraryIndex>,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
        DeezerConfig::default(),
    )
    .unwrap();
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &store,
        credentials as Arc<dyn CredentialStore>,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let view = handle.view_model();
    assert!(view.ready);
    assert_eq!(view.queue.len(), 0);
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test(start_paused = true)]
async fn debounced_queue_snapshot_writes_at_most_once_per_two_seconds() {
    let setup = local_setup().await;
    let queue_store = Arc::new(MemoryQueueStore::new());
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    wait_ready_no_timeout(&mut events).await;
    let first = item_with_title(&setup.items[0], "First");
    let second = item_with_title(&setup.items[0], "Second");
    handle.send(Command::QueueAdd(first)).await.unwrap();
    assert_eq!(events.recv().await.unwrap(), Event::QueueChanged);
    tokio::time::advance(Duration::from_millis(1000)).await;
    handle.send(Command::QueueAdd(second)).await.unwrap();
    assert_eq!(events.recv().await.unwrap(), Event::QueueChanged);
    tokio::time::advance(Duration::from_millis(1100)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(queue_store.saves(), 0, "write must be debounced");
    tokio::time::advance(Duration::from_millis(900)).await;
    for _ in 0..100 {
        if queue_store.saves() >= 1 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(queue_store.saves(), 1);
    let saved = queue_store.saved_snapshot().unwrap();
    assert_eq!(saved.items.len(), 2);
    tokio::time::advance(Duration::from_secs(30)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(queue_store.saves(), 1, "idle core must not poll or write");
    handle.send(Command::Quit).await.unwrap();
    let event = events.recv().await.unwrap();
    assert_eq!(event, Event::Shutdown);
    assert_eq!(queue_store.saves(), 2, "quit flushes the snapshot");
}

#[tokio::test(start_paused = true)]
async fn queue_store_failure_emits_event_and_store_stays_usable() {
    let setup = local_setup().await;
    let queue_store = Arc::new(MemoryQueueStore::new());
    queue_store.fail_next_save();
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    wait_ready_no_timeout(&mut events).await;
    handle
        .send(Command::QueueAdd(item_with_title(&setup.items[0], "One")))
        .await
        .unwrap();
    assert_eq!(events.recv().await.unwrap(), Event::QueueChanged);
    tokio::time::advance(Duration::from_secs(2)).await;
    let event = events.recv().await.unwrap();
    assert_eq!(
        event,
        Event::StoreError {
            message_key: ERROR_KEY_STORE
        }
    );
    assert!(queue_store.saved_snapshot().is_none());
    assert_eq!(queue_store.saves(), 1);
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        queue_store.saves(),
        1,
        "failed write must not retry automatically"
    );
    handle
        .send(Command::QueueAdd(item_with_title(&setup.items[0], "Two")))
        .await
        .unwrap();
    assert_eq!(events.recv().await.unwrap(), Event::QueueChanged);
    tokio::time::advance(Duration::from_secs(2)).await;
    for _ in 0..100 {
        if queue_store.saves() >= 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(queue_store.saves(), 2);
    assert_eq!(queue_store.saved_snapshot().unwrap().items.len(), 2);
    handle.send(Command::Quit).await.unwrap();
    assert_eq!(events.recv().await.unwrap(), Event::Shutdown);
}

async fn drive_track_to_end(handle: &deezly_audio::testing::TestOutputHandle) {
    for _ in 0..120 {
        if handle.render(2048).is_err() {
            break;
        }
        sleep(Duration::from_millis(2)).await;
    }
}

#[tokio::test]
async fn local_playback_pauses_seeks_and_flushes_snapshot() {
    let setup = local_setup().await;
    let queue_store = Arc::new(MemoryQueueStore::new());
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle
        .send(Command::QueueAdd(item_with_title(&setup.items[0], "Tone")))
        .await
        .unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.send(Command::PlayIndex(0)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    let samples = render_ready(&stream, 2048).await;
    assert!(samples.iter().any(|sample| sample.abs() > 0.01));
    let view = handle.view_model();
    assert_eq!(view.playback_state, PlaybackState::Playing);
    assert!(
        view.duration_ms.is_some_and(|duration| duration > 0),
        "pipeline duration is exposed in the view model"
    );
    let before_seek = queue_store.saves();
    handle.send(Command::Seek(250)).await.unwrap();
    wait_event(&mut events, |event| {
        *event == Event::Seeked { position_ms: 250 }
    })
    .await;
    assert_eq!(queue_store.saves(), before_seek + 1);
    let snapshot = queue_store.saved_snapshot().unwrap();
    assert_eq!(snapshot.position_ms, 250);
    assert_eq!(snapshot.current_index, Some(0));
    let before_pause = queue_store.saves();
    handle.send(Command::Pause).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Paused,
                ..
            }
        )
    })
    .await;
    assert_eq!(queue_store.saves(), before_pause + 1);
    let paused = handle.view_model();
    assert_eq!(paused.playback_state, PlaybackState::Paused);
    let saved = queue_store.saved_snapshot().unwrap();
    assert!(
        saved.position_ms >= 250,
        "paused snapshot position_ms={} saves={} before_pause={}",
        saved.position_ms,
        queue_store.saves(),
        before_pause
    );
    handle.send(Command::Resume).await.unwrap();
    wait_until(|| handle.view_model().playback_state == PlaybackState::Playing).await;
    assert_eq!(handle.view_model().playback_state, PlaybackState::Playing);
    handle.send(Command::Stop).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Stopped,
                ..
            }
        )
    })
    .await;
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn track_change_cancels_previous_pipeline_and_plays_next() {
    let setup = local_setup().await;
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let first = item_with_title(&setup.items[0], "First");
    let second = item_with_title(&setup.items[0], "Second");
    handle.send(Command::QueueAdd(first)).await.unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.send(Command::QueueAdd(second)).await.unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.send(Command::PlayIndex(0)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let old_stream = output.next_handle().await;
    render_ready(&old_stream, 1024).await;
    handle.send(Command::Next).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { current: Some(item) } if item.title == "Second")
    })
    .await;
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let new_stream = output.next_handle().await;
    let samples = render_ready(&new_stream, 1024).await;
    assert!(samples.iter().any(|sample| sample.abs() > 0.01));
    assert!(
        old_stream.render(512).is_err(),
        "previous pipeline must be stopped"
    );
    let view = handle.view_model();
    assert_eq!(view.current_index, Some(1));
    assert_eq!(view.playback_state, PlaybackState::Playing);
    assert!(view.error.is_none());
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn track_end_advances_queue_and_repeat_one_restarts_current() {
    let setup = local_setup().await;
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let first = item_with_title(&setup.items[0], "First");
    let second = item_with_title(&setup.items[0], "Second");
    handle.send(Command::QueueAdd(first)).await.unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.send(Command::QueueAdd(second)).await.unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.send(Command::PlayIndex(0)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let first_stream = output.next_handle().await;
    drive_track_to_end(&first_stream).await;
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { current: Some(item) } if item.title == "Second")
    })
    .await;
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    assert_eq!(handle.view_model().current_index, Some(1));
    let second_stream = output.next_handle().await;
    handle
        .send(Command::SetRepeat(deezly_domain::model::RepeatMode::One))
        .await
        .unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    drive_track_to_end(&second_stream).await;
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { current: Some(item) } if item.title == "Second")
    })
    .await;
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    assert_eq!(handle.view_model().current_index, Some(1));
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn output_unavailable_requires_manual_retry_and_stream_invalidation_resumes() {
    let setup = local_setup().await;
    let output = Arc::new(ToggleOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle
        .send(Command::QueueAdd(item_with_title(&setup.items[0], "Tone")))
        .await
        .unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    output.set_unavailable(true);
    handle.send(Command::Play).await.unwrap();
    wait_event(&mut events, |event| {
        *event
            == Event::Error {
                message_key: deezly_app::presentation::ERROR_KEY_UNAVAILABLE,
                retryable: true,
            }
    })
    .await;
    let view = handle.view_model();
    assert_eq!(view.playback_state, PlaybackState::Paused);
    assert_eq!(
        view.error,
        Some(deezly_app::core::ViewModelError {
            message_key: deezly_app::presentation::ERROR_KEY_UNAVAILABLE,
            retryable: true,
        })
    );
    sleep(Duration::from_millis(100)).await;
    assert_eq!(handle.view_model().playback_state, PlaybackState::Paused);
    output.set_unavailable(false);
    handle.send(Command::Retry).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    let samples = render_ready(&stream, 2048).await;
    assert!(samples.iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(handle.view_model().playback_state, PlaybackState::Playing);
    assert!(handle.view_model().error.is_none());
    stream.send_event(OutputEvent::StreamInvalidated).unwrap();
    for _ in 0..200 {
        if let Ok(samples) = stream.render(2048)
            && samples.iter().any(|sample| sample.abs() > 0.01)
        {
            break;
        }
        sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(handle.view_model().playback_state, PlaybackState::Playing);
    assert!(handle.view_model().error.is_none());
    stream.send_event(OutputEvent::DeviceNotAvailable).unwrap();
    wait_event(&mut events, |event| {
        *event
            == Event::Error {
                message_key: deezly_app::presentation::ERROR_KEY_UNAVAILABLE,
                retryable: true,
            }
    })
    .await;
    assert_eq!(handle.view_model().playback_state, PlaybackState::Paused);
    stream.send_event(OutputEvent::DeviceChanged).unwrap();
    wait_event(&mut events, |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Playing,
                ..
            }
        )
    })
    .await;
    assert!(handle.view_model().error.is_none());
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn seek_while_resolving_cancels_pending_work_and_restarts_at_target() {
    let setup = local_setup().await;
    let slow = Arc::new(SlowResolveProvider::new());
    let provider: Arc<dyn MusicProvider> = Arc::clone(&slow) as Arc<dyn MusicProvider>;
    let registry = setup.registry.with_entry(ProviderEntry::new(provider));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let item = QueueItem {
        provider_id: "slow".to_owned(),
        track_id: TrackId::new("slow-1"),
        title: "Slow".to_owned(),
        artist: "Test".to_owned(),
    };
    handle.send(Command::QueuePlayItem(item)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { .. })
    })
    .await;
    wait_until(|| slow.calls() >= 1).await;
    handle.send(Command::Seek(100)).await.unwrap();
    wait_until(|| slow.calls() >= 2).await;
    let view = handle.view_model();
    assert_eq!(view.position_ms, 100);
    assert_eq!(view.playback_state, PlaybackState::Playing);
    handle.send(Command::Stop).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Stopped,
                ..
            }
        )
    })
    .await;
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn stream_read_failure_pauses_with_manual_retry_and_no_retry_loop() {
    let setup = local_setup().await;
    let flaky = Arc::new(FlakyProvider::new(true, false));
    let provider: Arc<dyn MusicProvider> = Arc::clone(&flaky) as Arc<dyn MusicProvider>;
    let registry = setup.registry.with_entry(ProviderEntry::new(provider));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let item = QueueItem {
        provider_id: "flaky".to_owned(),
        track_id: TrackId::new("flaky-1"),
        title: "Flaky".to_owned(),
        artist: "Test".to_owned(),
    };
    handle.send(Command::QueuePlayItem(item)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::TrackChanged { .. })
    })
    .await;
    let mut saw_first_sound = false;
    for _ in 0..100 {
        let event = tokio::time::timeout(app_support::EVENT_TIMEOUT, events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            Event::FirstSound { .. } => saw_first_sound = true,
            Event::Error {
                message_key,
                retryable,
            } => {
                assert_eq!(message_key, "error.network");
                assert!(retryable);
                break;
            }
            _ => {}
        }
    }
    assert!(saw_first_sound, "failure happens after first sound");
    let view = handle.view_model();
    assert_eq!(view.playback_state, PlaybackState::Paused);
    assert_eq!(
        view.error,
        Some(deezly_app::core::ViewModelError {
            message_key: "error.network",
            retryable: true,
        })
    );
    assert_eq!(flaky.resolve_calls(), 1);
    sleep(Duration::from_millis(150)).await;
    assert_eq!(flaky.resolve_calls(), 1, "no automatic retry loop");
    flaky.set_fail_stream(false);
    handle.send(Command::Retry).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    let samples = render_ready(&stream, 2048).await;
    assert!(samples.iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(flaky.resolve_calls(), 2);
    let view = handle.view_model();
    assert_eq!(view.playback_state, PlaybackState::Playing);
    assert!(view.error.is_none());
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn resolve_failure_waits_for_manual_retry() {
    let setup = local_setup().await;
    let flaky = Arc::new(FlakyProvider::new(false, true));
    let provider: Arc<dyn MusicProvider> = Arc::clone(&flaky) as Arc<dyn MusicProvider>;
    let registry = setup.registry.with_entry(ProviderEntry::new(provider));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    let item = QueueItem {
        provider_id: "flaky".to_owned(),
        track_id: TrackId::new("flaky-1"),
        title: "Flaky".to_owned(),
        artist: "Test".to_owned(),
    };
    handle.send(Command::QueuePlayItem(item)).await.unwrap();
    wait_event(&mut events, |event| {
        *event
            == Event::Error {
                message_key: "error.network",
                retryable: true,
            }
    })
    .await;
    assert_eq!(flaky.resolve_calls(), 1);
    assert_eq!(handle.view_model().playback_state, PlaybackState::Paused);
    sleep(Duration::from_millis(150)).await;
    assert_eq!(flaky.resolve_calls(), 1);
    flaky.set_fail_resolve(false);
    handle.send(Command::Retry).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    render_ready(&stream, 1024).await;
    assert_eq!(flaky.resolve_calls(), 2);
    assert!(handle.view_model().error.is_none());
    handle.send(Command::Stop).await.unwrap();
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn sign_out_cancels_playback_purges_cache_and_removes_provider_queue_items() {
    let setup = local_setup().await;
    let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
    setup
        .credentials
        .store(&key, &SecretBytes::new(b"synthetic-arl".to_vec()))
        .unwrap();
    let now = deezly_app::clock::SystemClock.now_unix_seconds();
    setup
        .store
        .put_metadata(&CacheEntry {
            provider_id: "deezer".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "t1".to_owned(),
            payload_json: "{\"a\":1}".to_owned(),
            fetched_at: now,
        })
        .await
        .unwrap();
    setup
        .store
        .put_metadata(&CacheEntry {
            provider_id: "local".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "l1".to_owned(),
            payload_json: "{\"b\":2}".to_owned(),
            fetched_at: now,
        })
        .await
        .unwrap();
    let local = item_with_title(&setup.items[0], "Tone");
    let remote = QueueItem {
        provider_id: "deezer".to_owned(),
        track_id: TrackId::new("3135556"),
        title: "Remote".to_owned(),
        artist: "Artist".to_owned(),
    };
    let queue_store = Arc::new(MemoryQueueStore::with_snapshot(queue_snapshot(
        vec![local, remote],
        Some(0),
        0,
    )));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        Arc::clone(&output) as Arc<dyn deezly_app::core::OutputBackendFactory>,
        Arc::new(deezly_app::clock::SystemClock),
        Measurement::disabled(),
        notifier,
        Arc::clone(&queue_store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle.send(Command::PlayIndex(0)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    render_ready(&stream, 1024).await;
    handle.send(Command::SignOut).await.unwrap();
    wait_event(
        &mut events,
        |event| matches!(event, Event::SignedOut { provider_id } if provider_id == "deezer"),
    )
    .await;
    assert!(setup.credentials.load(&key).unwrap().is_none());
    assert!(stream.render(512).is_err());
    let stats = setup.store.cache_stats().await.unwrap();
    assert_eq!(stats.entries, 1);
    let view = handle.view_model();
    assert_eq!(view.queue.len(), 1);
    assert_eq!(view.queue[0].provider_id, "local");
    assert_eq!(view.playback_state, PlaybackState::Stopped);
    assert!(view.account.is_none());
    let saved = queue_store.saved_snapshot().unwrap();
    assert_eq!(saved.items.len(), 1);
    assert_eq!(saved.items[0].provider_id, "local");
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn search_and_account_data_are_never_cached_and_clear_cache_reclaims_rows() {
    let setup = local_setup().await;
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle
        .send(Command::Browse {
            provider_id: "fake".to_owned(),
            request: BrowseRequest::Search {
                query: "aurora".to_owned(),
                cursor: None,
            },
        })
        .await
        .unwrap();
    let event = wait_event(&mut events, |event| {
        matches!(
            event,
            Event::BrowseLoaded {
                result: BrowseResult::Search { .. },
                ..
            }
        )
    })
    .await;
    if let Event::BrowseLoaded {
        result: BrowseResult::Search { page, .. },
        ..
    } = event
    {
        let item_count = page.items.len();
        assert_ne!(item_count, 0);
    }
    assert_eq!(setup.store.cache_stats().await.unwrap().entries, 0);
    for request in [
        BrowseRequest::AccountPlaylists { cursor: None },
        BrowseRequest::Favourites { cursor: None },
    ] {
        handle
            .send(Command::Browse {
                provider_id: "fake".to_owned(),
                request,
            })
            .await
            .unwrap();
        wait_event(&mut events, |event| {
            matches!(event, Event::BrowseLoaded { .. })
        })
        .await;
    }
    assert_eq!(setup.store.cache_stats().await.unwrap().entries, 0);
    handle
        .send(Command::Browse {
            provider_id: "fake".to_owned(),
            request: BrowseRequest::Track(TrackId::new("track-1")),
        })
        .await
        .unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::BrowseLoaded { .. })
    })
    .await;
    assert_eq!(setup.store.cache_stats().await.unwrap().entries, 1);
    handle
        .send(Command::Browse {
            provider_id: "fake".to_owned(),
            request: BrowseRequest::Track(TrackId::new("track-1")),
        })
        .await
        .unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::BrowseLoaded { .. })
    })
    .await;
    assert_eq!(setup.store.cache_stats().await.unwrap().entries, 1);
    setup
        .store
        .put_metadata(&CacheEntry {
            provider_id: "local".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "l1".to_owned(),
            payload_json: "{\"c\":3}".to_owned(),
            fetched_at: 1_000_000_000,
        })
        .await
        .unwrap();
    handle.send(Command::ClearCache).await.unwrap();
    let event = wait_event(&mut events, |event| {
        matches!(event, Event::CacheCleared { .. })
    })
    .await;
    if let Event::CacheCleared {
        removed_entries,
        reclaimed_bytes,
    } = event
    {
        assert_eq!(removed_entries, 2);
        assert!(reclaimed_bytes > 0);
    }
    assert_eq!(setup.store.cache_stats().await.unwrap().entries, 0);
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

fn measure_events(path: &std::path::Path) -> Vec<serde_json::Value> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[tokio::test]
async fn measurement_emits_json_lines_only_when_enabled() {
    let setup = local_setup().await;
    let logs = setup.dir.path().join("logs");
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let measurement = Measurement::with_writer(true, &logs, Box::new(std::io::sink()));
    let (handle, mut events) = AppCore::spawn(config(
        setup.registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output.clone(),
        Arc::new(deezly_app::clock::SystemClock),
        measurement,
        notifier,
        Arc::clone(&setup.store) as Arc<dyn QueueSnapshotStore>,
    ))
    .unwrap();
    assert!(handle.measurement_enabled());
    wait_ready(&mut events).await;
    let measure_path = logs.join(deezly_app::measure::MEASURE_FILE_NAME);
    handle.report_first_frame();
    handle
        .send(Command::QueueAdd(item_with_title(&setup.items[0], "Tone")))
        .await
        .unwrap();
    wait_event(&mut events, |event| *event == Event::QueueChanged).await;
    handle.report_frame_stats(FrameStats {
        frames: 600,
        interval_p50_us: 16_600,
        interval_p95_us: 16_900,
        interval_p99_us: 17_200,
        app_work_p50_us: 1_500,
        app_work_p95_us: 2_800,
        refresh_hz: Some(60),
    });
    handle.send(Command::PlayIndex(0)).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    render_ready(&stream, 1024).await;
    handle.send(Command::Stop).await.unwrap();
    wait_event(&mut events, |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Stopped,
                ..
            }
        )
    })
    .await;
    for _ in 0..100 {
        let names: Vec<String> = measure_events(&measure_path)
            .iter()
            .filter_map(|event| event["event"].as_str().map(str::to_owned))
            .collect();
        if names.iter().any(|name| name == "frame_stats")
            && names.iter().any(|name| name == "track_started")
            && names.iter().any(|name| name == "track_ended")
        {
            break;
        }
        sleep(Duration::from_millis(5)).await;
    }
    let parsed = measure_events(&measure_path);
    let names: Vec<&str> = parsed
        .iter()
        .filter_map(|event| event["event"].as_str())
        .collect();
    assert!(names.contains(&"start"));
    assert!(names.contains(&"ready"));
    assert!(names.contains(&"first_frame"));
    assert!(names.contains(&"frame_stats"));
    assert!(names.contains(&"track_started"));
    assert!(names.contains(&"first_sound"));
    assert!(names.contains(&"track_ended"));
    let first_sound = parsed
        .iter()
        .find(|event| event["event"] == "first_sound")
        .unwrap();
    assert_eq!(first_sound["source"], "local");
    assert_eq!(first_sound["start_threshold_ms"], 250);
    assert!(first_sound["format"].as_str().unwrap().contains("wave"));
    let stats = parsed
        .iter()
        .find(|event| event["event"] == "frame_stats")
        .unwrap();
    assert_eq!(stats["frames"], 600);
    assert_eq!(stats["refresh_hz"], 60);
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn sign_out_cancels_pending_sign_in_without_storing_credential() {
    let setup = local_setup().await;
    let provider = Arc::new(SlowResolveProvider::with_auth_gate());
    let registry = setup.registry.with_entry(ProviderEntry::new(
        Arc::clone(&provider) as Arc<dyn MusicProvider>
    ));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle
        .send(Command::SignIn {
            provider_id: "slow".to_owned(),
            credential: SecretBytes::new(b"late-arl".to_vec()),
        })
        .await
        .unwrap();
    wait_until(|| provider.auth_started()).await;
    handle.send(Command::SignOut).await.unwrap();
    wait_event(
        &mut events,
        |event| matches!(event, Event::SignedOut { provider_id } if provider_id == "deezer"),
    )
    .await;
    provider.release_auth();
    sleep(Duration::from_millis(100)).await;
    let key = CredentialKey::new(ProviderId::new("slow"), CredentialKind::SessionCookie);
    assert!(
        setup.credentials.load(&key).unwrap().is_none(),
        "a sign-in finishing after sign-out must not leave a stored credential"
    );
    let view = handle.view_model();
    assert!(view.signed_in_provider.is_none());
    assert!(view.account.is_none());
    let mut leftover = Vec::new();
    while let Some(event) = events.try_recv() {
        leftover.push(event);
    }
    assert!(
        !leftover
            .iter()
            .any(|event| matches!(event, Event::SignedIn { .. })),
        "no late SignedIn event after sign-out: {leftover:?}"
    );
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

#[tokio::test]
async fn stale_cache_refresh_auth_expired_triggers_sign_in_prompt() {
    let setup = local_setup().await;
    let provider = Arc::new(FlakyProvider::new(false, false));
    let cancel = CancellationToken::new();
    let track = provider
        .track(&TrackId::new("track-1"), &cancel)
        .await
        .unwrap();
    let payload = serde_json::to_string(&track).unwrap();
    let now = deezly_app::clock::SystemClock.now_unix_seconds();
    setup
        .store
        .put_metadata(&CacheEntry {
            provider_id: "flaky".to_owned(),
            kind: CacheEntityKind::Track,
            entity_id: "track-1".to_owned(),
            payload_json: payload,
            fetched_at: now - 25 * 60 * 60,
        })
        .await
        .unwrap();
    provider.set_fail_track(true);
    let registry = setup.registry.with_entry(ProviderEntry::new(
        Arc::clone(&provider) as Arc<dyn MusicProvider>
    ));
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let (handle, mut events) = AppCore::spawn(simple_config(
        registry,
        &setup.store,
        Arc::clone(&setup.credentials) as Arc<dyn CredentialStore>,
        output,
        Measurement::disabled(),
        notifier,
    ))
    .unwrap();
    wait_ready(&mut events).await;
    handle
        .send(Command::Browse {
            provider_id: "flaky".to_owned(),
            request: BrowseRequest::Track(TrackId::new("track-1")),
        })
        .await
        .unwrap();
    let auth_event = wait_event(&mut events, |event| {
        matches!(event, Event::AuthRequired { .. })
    })
    .await;
    assert!(
        matches!(
            auth_event,
            Event::AuthRequired {
                prompt: true,
                credential_deleted: true
            }
        ),
        "stale refresh auth expiry prompts once: {auth_event:?}"
    );
    let browse_event = wait_event(&mut events, |event| {
        matches!(event, Event::BrowseLoaded { .. })
    })
    .await;
    assert!(
        matches!(browse_event, Event::BrowseLoaded { stale: true, .. }),
        "stale payload is still served: {browse_event:?}"
    );
    handle.send(Command::Quit).await.unwrap();
    wait_event(&mut events, |event| *event == Event::Shutdown).await;
}

struct SlowResolveProvider {
    inner: FakeProvider,
    resolve_calls: Arc<AtomicUsize>,
    fail_track: AtomicBool,
    auth_gate: Option<Arc<tokio::sync::Notify>>,
    auth_started: Arc<AtomicBool>,
}

impl SlowResolveProvider {
    fn new() -> Self {
        Self {
            inner: FakeProvider::new(),
            resolve_calls: Arc::new(AtomicUsize::new(0)),
            fail_track: AtomicBool::new(false),
            auth_gate: None,
            auth_started: Arc::new(AtomicBool::new(false)),
        }
    }

    fn with_auth_gate() -> Self {
        Self {
            inner: FakeProvider::new(),
            resolve_calls: Arc::new(AtomicUsize::new(0)),
            fail_track: AtomicBool::new(false),
            auth_gate: Some(Arc::new(tokio::sync::Notify::new())),
            auth_started: Arc::new(AtomicBool::new(false)),
        }
    }

    fn calls(&self) -> usize {
        self.resolve_calls.load(Ordering::SeqCst)
    }

    fn auth_started(&self) -> bool {
        self.auth_started.load(Ordering::SeqCst)
    }

    fn release_auth(&self) {
        if let Some(gate) = &self.auth_gate {
            gate.notify_one();
        }
    }
}

#[async_trait]
impl MusicProvider for SlowResolveProvider {
    fn id(&self) -> &'static str {
        "slow"
    }

    fn capabilities(&self) -> deezly_domain::capability::Capabilities {
        self.inner.capabilities()
    }

    fn rate_budget(&self) -> Option<deezly_domain::model::RateBudget> {
        None
    }

    async fn authenticate(
        &self,
        _credential: &str,
        _cancel: &CancellationToken,
    ) -> Result<Account, ProviderError> {
        let Some(gate) = &self.auth_gate else {
            return Err(ProviderError::unsupported());
        };
        self.auth_started.store(true, Ordering::SeqCst);
        gate.notified().await;
        Ok(Account {
            id: "late-1".to_owned(),
            display_name: "Late Sign-In".to_owned(),
        })
    }

    async fn account(&self, _cancel: &CancellationToken) -> Result<Account, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn search(
        &self,
        _query: &str,
        _cursor: Option<Cursor>,
        _cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn artist(
        &self,
        _id: &ArtistId,
        _cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn album(
        &self,
        _id: &AlbumId,
        _cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        if self.fail_track.load(Ordering::SeqCst) {
            return Err(ProviderError::auth_expired(std::io::Error::other(
                "synthetic expired session on metadata refresh",
            )));
        }
        self.inner.track(id, cancel).await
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
        _track_id: &TrackId,
        _quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError> {
        self.resolve_calls.fetch_add(1, Ordering::SeqCst);
        tokio::select! {
            () = std::future::pending::<()>() => Err(ProviderError::unavailable(std::io::Error::other("unreachable"))),
            () = cancel.cancelled() => Err(ProviderError::cancelled()),
        }
    }

    async fn lyrics(
        &self,
        _track_id: &TrackId,
        _cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::unsupported())
    }
}

struct FlakyProvider {
    inner: FakeProvider,
    fail_stream: AtomicBool,
    fail_resolve: AtomicBool,
    fail_track: AtomicBool,
    resolve_calls: AtomicUsize,
}

impl FlakyProvider {
    fn new(fail_stream: bool, fail_resolve: bool) -> Self {
        Self {
            inner: FakeProvider::new(),
            fail_stream: AtomicBool::new(fail_stream),
            fail_resolve: AtomicBool::new(fail_resolve),
            fail_track: AtomicBool::new(false),
            resolve_calls: AtomicUsize::new(0),
        }
    }

    fn set_fail_track(&self, value: bool) {
        self.fail_track.store(value, Ordering::SeqCst);
    }

    fn set_fail_stream(&self, value: bool) {
        self.fail_stream.store(value, Ordering::SeqCst);
    }

    fn set_fail_resolve(&self, value: bool) {
        self.fail_resolve.store(value, Ordering::SeqCst);
    }

    fn resolve_calls(&self) -> usize {
        self.resolve_calls.load(Ordering::SeqCst)
    }
}

struct FlakyReader {
    data: Arc<Vec<u8>>,
    fail_after_read: Option<usize>,
    reads: usize,
}

#[async_trait]
impl AudioReader for FlakyReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let start_usize = usize::try_from(start).unwrap_or(self.data.len());
        self.reads += 1;
        if self
            .fail_after_read
            .is_some_and(|limit| self.reads >= limit)
        {
            return Err(ProviderError::network(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "synthetic stream read timeout",
            )));
        }
        if start_usize >= self.data.len() || length == 0 {
            return Ok(Vec::new());
        }
        let end = start_usize.saturating_add(length).min(self.data.len());
        Ok(self.data[start_usize..end].to_vec())
    }
}

#[async_trait]
impl MusicProvider for FlakyProvider {
    fn id(&self) -> &'static str {
        "flaky"
    }

    fn capabilities(&self) -> deezly_domain::capability::Capabilities {
        self.inner.capabilities()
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
        _query: &str,
        _cursor: Option<Cursor>,
        _cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn artist(
        &self,
        _id: &ArtistId,
        _cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn album(
        &self,
        _id: &AlbumId,
        _cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        Err(ProviderError::unsupported())
    }

    async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        if self.fail_track.load(Ordering::SeqCst) {
            return Err(ProviderError::auth_expired(std::io::Error::other(
                "synthetic expired session on metadata refresh",
            )));
        }
        self.inner.track(id, cancel).await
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
        _track_id: &TrackId,
        _quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError> {
        self.resolve_calls.fetch_add(1, Ordering::SeqCst);
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        if self.fail_resolve.load(Ordering::SeqCst) {
            return Err(ProviderError::network(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "synthetic resolve timeout",
            )));
        }
        let data = Arc::new(TONE_WAV.to_vec());
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let fail_after_read = self.fail_stream.load(Ordering::SeqCst).then_some(3);
        Ok(AudioSource::new(
            Some(len),
            true,
            Some("wav".to_owned()),
            FlakyReader {
                data,
                fail_after_read,
                reads: 0,
            },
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
