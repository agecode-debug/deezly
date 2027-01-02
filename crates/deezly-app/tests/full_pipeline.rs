//! Full application core pipeline test: a synthetic Deezer WAV stream plays
//! through `AppCore`, is paused, sought and rebuilt on stream invalidation,
//! sends one listen report, rotates verbose logs to the local log file, and
//! writes no audio, ciphertext, plaintext marker, URL or secret to disk or
//! logs (REQ-303, REQ-402, REQ-502, REQ-601, NFR-011, TM-05, TM-06, TM-20).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "integration test runs one end-to-end scenario and scans its files and logs"
)]

mod app_support;
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use app_support::{CountNotifier, TestOutputFactory, render_ready, wait_ready};
use deezly_app::clock::SystemClock;
use deezly_app::core::{
    AppConfig, AppCore, Command, Event, EventReceiver, Notifier, OutputBackendFactory,
};
use deezly_app::logfile::{LOG_FILE_NAME, RotatingLog};
use deezly_app::logging::log_filter;
use deezly_app::measure::Measurement;
use deezly_app::providers::registered_providers;
use deezly_audio::OutputEvent;
use deezly_domain::ids::TrackId;
use deezly_domain::playback::PlaybackState;
use deezly_domain::snapshot::QueueItem;
use deezly_domain::store::{
    LibraryIndex, LocalPlaylistStore, MetadataCache, QueueSnapshotStore, SettingsStore,
};
use deezly_store::SqliteStore;
use support::{
    ARL, LICENSE_TOKEN, MEDIA_SIGNATURE, PLAINTEXT_MARKER, SharedCapture, TRACK_ID, TRACK_TOKEN,
    TestHarness, hex, wav_with_marker,
};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::prelude::*;

fn collect_files(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

async fn expect_event<F>(events: &mut EventReceiver, label: &str, predicate: F) -> Event
where
    F: Fn(&Event) -> bool,
{
    for _ in 0..1000 {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .unwrap_or_else(|_| panic!("timeout waiting for {label}"))
            .expect("event channel open");
        if predicate(&event) {
            return event;
        }
    }
    panic!("expected event {label} was not received");
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[tokio::test]
async fn full_deezer_playback_through_app_core_writes_no_audio_or_secret() {
    let capture = SharedCapture::default();
    let directory = tempfile::tempdir().unwrap();
    let app_support = directory.path().join("app.deezly.music");
    let logs_dir = app_support.join("logs");
    std::fs::create_dir_all(&app_support).unwrap();
    let rotating = RotatingLog::new(&logs_dir).unwrap();
    let capture_layer = tracing_subscriber::fmt::layer()
        .with_writer(capture.clone())
        .with_ansi(false)
        .with_filter(log_filter(true));
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(rotating.clone())
        .with_ansi(false)
        .with_filter(log_filter(true));
    let subscriber = tracing_subscriber::registry()
        .with(capture_layer)
        .with(file_layer);
    let subscriber_guard = tracing::subscriber::set_default(subscriber);

    let database = app_support.join("deezly.db");
    let harness = TestHarness::new_with_plain(wav_with_marker(140_000));
    let store = Arc::new(SqliteStore::open(&database).unwrap().store);
    let index: Arc<dyn LibraryIndex> = Arc::clone(&store) as Arc<dyn LibraryIndex>;
    let registry =
        registered_providers(index, harness.credential_store(), harness.config.clone()).unwrap();
    let provider = registry.deezer();
    let cancel = CancellationToken::new();
    provider
        .set_session_key(&harness.master, &cancel)
        .await
        .unwrap();
    let output = Arc::new(TestOutputFactory::new());
    let notifier = Arc::new(CountNotifier::default());
    let cfg = AppConfig {
        providers: registry,
        settings: Arc::clone(&store) as Arc<dyn SettingsStore>,
        metadata_cache: Arc::clone(&store) as Arc<dyn MetadataCache>,
        queue_snapshots: Arc::clone(&store) as Arc<dyn QueueSnapshotStore>,
        credentials: harness.credential_store(),
        local_playlists: Arc::clone(&store) as Arc<dyn LocalPlaylistStore>,
        library_index: Arc::clone(&store) as Arc<dyn LibraryIndex>,
        output_backend: Arc::clone(&output) as Arc<dyn OutputBackendFactory>,
        clock: Arc::new(SystemClock),
        measurement: Measurement::disabled(),
        notifier: Arc::clone(&notifier) as Arc<dyn Notifier>,
    };
    let (handle, mut events) = AppCore::spawn(cfg).unwrap();
    wait_ready(&mut events).await;
    assert!(
        !logs_dir
            .join(deezly_app::measure::MEASURE_FILE_NAME)
            .exists()
    );
    let item = QueueItem {
        provider_id: "deezer".to_owned(),
        track_id: TrackId::new(TRACK_ID),
        title: "Synthetic Track".to_owned(),
        artist: "Synthetic Artist".to_owned(),
    };
    handle.send(Command::QueuePlayItem(item)).await.unwrap();
    expect_event(&mut events, "first sound", |event| {
        matches!(event, Event::FirstSound { .. })
    })
    .await;
    let stream = output.next_handle().await;
    let samples = render_ready(&stream, 4096).await;
    assert!(
        samples.iter().any(|sample| sample.abs() > 0.01),
        "deezer audio decoded and rendered"
    );
    harness.wait_for_listen_report().await;

    handle.send(Command::Pause).await.unwrap();
    expect_event(&mut events, "paused", |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Paused,
                ..
            }
        )
    })
    .await;
    assert!(
        handle.view_model().position_ms > 0,
        "pause flushed position"
    );
    handle.send(Command::Resume).await.unwrap();
    expect_event(&mut events, "resumed", |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Playing,
                ..
            }
        )
    })
    .await;

    stream.send_event(OutputEvent::StreamInvalidated).unwrap();
    let rebuilt = stream.next_stream().unwrap();
    assert_eq!(rebuilt.channels, 1);
    let mut rebuilt_samples = false;
    for _ in 0..500 {
        if let Ok(rendered) = stream.render(2048)
            && rendered.iter().any(|sample| sample.abs() > 0.001)
        {
            rebuilt_samples = true;
            break;
        }
        sleep(Duration::from_millis(2)).await;
    }
    assert!(rebuilt_samples, "rebuilt output stream renders audio again");
    assert_eq!(handle.view_model().playback_state, PlaybackState::Playing);
    assert!(handle.view_model().error.is_none());

    handle.send(Command::Seek(100)).await.unwrap();
    expect_event(&mut events, "seeked", |event| {
        matches!(event, Event::Seeked { .. })
    })
    .await;
    let _ = render_ready(&stream, 1024).await;
    handle.send(Command::Stop).await.unwrap();
    expect_event(&mut events, "stopped", |event| {
        matches!(
            event,
            Event::PlaybackStateChanged {
                state: PlaybackState::Stopped,
                ..
            }
        )
    })
    .await;
    sleep(Duration::from_millis(50)).await;
    let listen_calls = harness
        .state
        .log_listen_calls
        .load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        listen_calls, 1,
        "one playback session sends exactly one listen report"
    );
    handle.send(Command::Quit).await.unwrap();
    expect_event(&mut events, "shutdown", |event| *event == Event::Shutdown).await;
    rotating.flush().unwrap();

    let captured = capture.text();
    assert!(
        captured.contains("deezly"),
        "verbose logging captured Deezly events: {captured}"
    );
    let master_hex = hex(&harness.master);
    let track_key_hex = hex(&harness.track_key);
    let marker_text = std::str::from_utf8(PLAINTEXT_MARKER).unwrap();
    for forbidden in [
        ARL,
        LICENSE_TOKEN,
        TRACK_TOKEN,
        MEDIA_SIGNATURE,
        master_hex.as_str(),
        track_key_hex.as_str(),
        marker_text,
        harness.base_url.as_str(),
    ] {
        assert!(
            !captured.contains(forbidden),
            "captured logs contain forbidden text {forbidden:?}"
        );
    }
    let active_log = std::fs::read_to_string(logs_dir.join(LOG_FILE_NAME)).unwrap();
    assert!(
        !active_log.is_empty(),
        "rotating log file received verbose logs"
    );

    let mut files = Vec::new();
    collect_files(directory.path(), &mut files);
    assert!(
        files
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == "deezly.db")),
        "the SQLite store file exists"
    );
    assert!(
        files
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == "deezly.log")),
        "the rotating log file exists"
    );
    let forbidden_needles: Vec<Vec<u8>> = vec![
        ARL.as_bytes().to_vec(),
        LICENSE_TOKEN.as_bytes().to_vec(),
        TRACK_TOKEN.as_bytes().to_vec(),
        MEDIA_SIGNATURE.as_bytes().to_vec(),
        PLAINTEXT_MARKER.to_vec(),
        harness.master.to_vec(),
        harness.track_key.to_vec(),
        master_hex.into_bytes(),
        track_key_hex.into_bytes(),
        harness.encrypted[..4096].to_vec(),
        harness.base_url.as_bytes().to_vec(),
    ];
    for file in &files {
        let name = file
            .file_name()
            .map_or_else(String::new, |value| value.to_string_lossy().into_owned());
        for extension in ["flac", "mp3", "m4a", "ogg", "wav", "aac", "opus"] {
            assert!(
                !name.to_ascii_lowercase().ends_with(extension),
                "audio file written to disk: {}",
                file.display()
            );
        }
        let bytes = std::fs::read(file).unwrap();
        for needle in &forbidden_needles {
            assert!(
                !contains(&bytes, needle),
                "{} contains forbidden bytes ({} bytes)",
                file.display(),
                needle.len()
            );
        }
    }
    drop(subscriber_guard);
    drop(handle);
    drop(harness);
    drop(store);
}
