//! Storage-layer guardrail test: a full Deezer playback path through the app
//! registry writes no audio, ciphertext, plaintext, signed URL or secret to the
//! application-support directory or to captured logs (REQ-209, REQ-502, TM-05,
//! TM-06).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration test scans synthetic files and captured logs in one end-to-end scenario"
)]

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use deezly_app::logging::log_filter;
use deezly_app::providers::registered_providers;
use deezly_domain::ids::TrackId;
use deezly_domain::provider::MusicProvider;
use deezly_domain::store::{LibraryIndex, LocalFavouritesStore};
use deezly_store::SqliteStore;
use support::{
    ARL, LICENSE_TOKEN, MEDIA_SIGNATURE, PLAINTEXT_MARKER, SharedCapture, TRACK_ID, TRACK_TOKEN,
    TestHarness, hex,
};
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

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[tokio::test]
async fn playback_writes_no_audio_or_secret_to_disk_or_logs() {
    let capture = SharedCapture::default();
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(capture.clone())
        .with_ansi(false)
        .with_filter(log_filter(true));
    let subscriber = tracing_subscriber::registry().with(layer);
    let _guard = tracing::subscriber::set_default(subscriber);

    let directory = tempfile::tempdir().unwrap();
    let app_support = directory.path().join("app.deezly.music");
    std::fs::create_dir_all(&app_support).unwrap();
    let database = app_support.join("deezly.db");

    let harness = TestHarness::new(70_000);
    let store = SqliteStore::open(&database).unwrap().store;
    store
        .set_local_favourite(&TrackId::new("local-marker"), true)
        .await
        .unwrap();
    let index: Arc<dyn LibraryIndex> = Arc::new(store.clone());
    let registry =
        registered_providers(index, harness.credential_store(), harness.config.clone()).unwrap();
    let provider = registry.deezer();
    let cancel = CancellationToken::new();

    provider
        .set_session_key(&harness.master, &cancel)
        .await
        .unwrap();
    let mut source = provider
        .resolve_audio(&TrackId::new(TRACK_ID), Some("FLAC"), &cancel)
        .await
        .unwrap();
    assert_eq!(source.length(), Some(harness.plain.len() as u64));
    let decrypted = source
        .read_range(0, harness.plain.len(), &cancel)
        .await
        .unwrap();
    assert_eq!(decrypted, harness.plain);
    harness.wait_for_listen_report().await;
    assert_eq!(
        harness
            .state
            .log_listen_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );

    let logs = capture.text();
    assert!(
        logs.contains("deezly_provider_deezer"),
        "captured logs should contain provider events:\n{logs}"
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
            !logs.contains(forbidden),
            "captured logs contain forbidden text {forbidden:?}"
        );
    }

    drop(source);
    drop(registry);
    drop(store);

    let mut files = Vec::new();
    collect_files(directory.path(), &mut files);
    assert!(
        files
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == "deezly.db")),
        "the SQLite store file should exist"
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
        assert!(
            !name.contains("deezly.log"),
            "log file written during the storage test: {}",
            file.display()
        );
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
}
