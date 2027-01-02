//! Shared fixtures for application core integration tests.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::missing_const_for_fn,
    clippy::redundant_pub_crate,
    clippy::significant_drop_in_scrutinee,
    clippy::future_not_send,
    dead_code,
    reason = "integration test helpers share synthetic fixtures and mock handles across test files"
)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use deezly_app::clock::{Clock, SystemClock};
use deezly_app::core::{AppConfig, Event, EventReceiver, Notifier, OutputBackendFactory};
use deezly_app::measure::Measurement;
use deezly_app::providers::{ProviderRegistry, registered_providers};
use deezly_audio::OutputBackend;
use deezly_audio::testing::{TestOutputBackend, TestOutputHandle};
use deezly_domain::credential::CredentialStore;
use deezly_domain::model::RepeatMode;
use deezly_domain::snapshot::{QueueItem, QueueSnapshot};
use deezly_domain::store::{
    LibraryIndex, LocalPlaylistStore, MetadataCache, QueueSnapshotStore, SettingsStore, StoreError,
};
use deezly_keychain::MemoryCredentialStore;
use deezly_provider_deezer::DeezerConfig;
use deezly_store::SqliteStore;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

pub(crate) const TONE_WAV: &[u8] = include_bytes!("../../../deezly-audio/tests/fixtures/tone.wav");
pub(crate) const EVENT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct CountNotifier {
    count: AtomicUsize,
}

impl CountNotifier {
    pub(crate) fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    pub(crate) fn reset(&self) {
        self.count.store(0, Ordering::SeqCst);
    }
}

impl Notifier for CountNotifier {
    fn notify(&self) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) struct TestOutputFactory {
    handles: Arc<Mutex<Vec<TestOutputHandle>>>,
}

impl TestOutputFactory {
    pub(crate) fn new() -> Self {
        Self {
            handles: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub(crate) async fn next_handle(&self) -> TestOutputHandle {
        for _ in 0..1000 {
            if let Some(handle) = self.handles.lock().unwrap().pop() {
                return handle;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("no test output stream was opened");
    }
}

impl OutputBackendFactory for TestOutputFactory {
    fn create(&self) -> Box<dyn OutputBackend> {
        let (backend, handle) = TestOutputBackend::accept_all();
        self.handles.lock().unwrap().push(handle);
        Box::new(backend)
    }
}

pub(crate) struct ToggleOutputFactory {
    unavailable: AtomicBool,
    handles: Arc<Mutex<Vec<TestOutputHandle>>>,
}

impl ToggleOutputFactory {
    pub(crate) fn new() -> Self {
        Self {
            unavailable: AtomicBool::new(false),
            handles: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub(crate) fn set_unavailable(&self, value: bool) {
        self.unavailable.store(value, Ordering::SeqCst);
    }

    pub(crate) async fn next_handle(&self) -> TestOutputHandle {
        for _ in 0..1000 {
            if let Some(handle) = self.handles.lock().unwrap().pop() {
                return handle;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("no test output stream was opened");
    }
}

impl OutputBackendFactory for ToggleOutputFactory {
    fn create(&self) -> Box<dyn OutputBackend> {
        if self.unavailable.load(Ordering::SeqCst) {
            let (backend, _handle) = TestOutputBackend::unavailable();
            Box::new(backend)
        } else {
            let (backend, handle) = TestOutputBackend::accept_all();
            self.handles.lock().unwrap().push(handle);
            Box::new(backend)
        }
    }
}

pub(crate) struct TestClock {
    now: AtomicI64,
}

impl TestClock {
    pub(crate) fn new(seconds: i64) -> Self {
        Self {
            now: AtomicI64::new(seconds),
        }
    }

    pub(crate) fn advance(&self, seconds: i64) {
        self.now.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_unix_seconds(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
pub(crate) struct MemoryQueueStore {
    snapshot: Mutex<Option<QueueSnapshot>>,
    saves: AtomicUsize,
    clears: AtomicUsize,
    fail_next_save: AtomicBool,
    fail_next_clear: AtomicBool,
    pub(crate) fail_load: AtomicBool,
}

impl MemoryQueueStore {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_snapshot(snapshot: QueueSnapshot) -> Self {
        Self {
            snapshot: Mutex::new(Some(snapshot)),
            ..Self::default()
        }
    }

    pub(crate) fn saves(&self) -> usize {
        self.saves.load(Ordering::SeqCst)
    }

    pub(crate) fn clears(&self) -> usize {
        self.clears.load(Ordering::SeqCst)
    }

    pub(crate) fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }

    pub(crate) fn saved_snapshot(&self) -> Option<QueueSnapshot> {
        self.snapshot.lock().unwrap().clone()
    }
}

#[async_trait]
impl QueueSnapshotStore for MemoryQueueStore {
    async fn load_queue_snapshot(&self) -> Result<Option<QueueSnapshot>, StoreError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(StoreError::backend(std::io::Error::other(
                "synthetic load failure",
            )));
        }
        Ok(self.snapshot.lock().unwrap().clone())
    }

    async fn save_queue_snapshot(&self, snapshot: &QueueSnapshot) -> Result<(), StoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::backend(std::io::Error::other(
                "synthetic save failure",
            )));
        }
        *self.snapshot.lock().unwrap() = Some(snapshot.clone());
        Ok(())
    }

    async fn clear_queue_snapshot(&self) -> Result<(), StoreError> {
        self.clears.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_clear.swap(false, Ordering::SeqCst) {
            return Err(StoreError::backend(std::io::Error::other(
                "synthetic clear failure",
            )));
        }
        *self.snapshot.lock().unwrap() = None;
        Ok(())
    }
}

pub(crate) struct LocalSetup {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) store: Arc<SqliteStore>,
    pub(crate) credentials: Arc<MemoryCredentialStore>,
    pub(crate) registry: ProviderRegistry,
    pub(crate) items: Vec<QueueItem>,
}

pub(crate) async fn local_setup() -> LocalSetup {
    local_setup_with_config(DeezerConfig::default()).await
}

pub(crate) async fn local_setup_with_config(deezer_config: DeezerConfig) -> LocalSetup {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(music.join("tone.wav"), TONE_WAV).unwrap();
    let store_dir = dir.path().join("app.deezly.music");
    std::fs::create_dir_all(&store_dir).unwrap();
    let store = Arc::new(
        SqliteStore::open(store_dir.join("deezly.db"))
            .unwrap()
            .store,
    );
    let credentials = Arc::new(MemoryCredentialStore::new());
    let registry = registered_providers(
        Arc::clone(&store) as Arc<dyn LibraryIndex>,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
        deezer_config,
    )
    .unwrap();
    registry
        .local()
        .scan_folder(&music, &CancellationToken::new())
        .await
        .unwrap();
    let tracks = store.list_tracks().await.unwrap();
    assert_eq!(tracks.len(), 1);
    let items = tracks
        .iter()
        .map(|track| QueueItem::from_track("local", &track.to_track()))
        .collect();
    LocalSetup {
        dir,
        store,
        credentials,
        registry,
        items,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "test configuration helper passes injected ports explicitly"
)]
pub(crate) fn config(
    providers: ProviderRegistry,
    store: &Arc<SqliteStore>,
    credentials: Arc<dyn CredentialStore>,
    output: Arc<dyn OutputBackendFactory>,
    clock: Arc<dyn Clock>,
    measurement: Measurement,
    notifier: Arc<dyn Notifier>,
    queue_snapshots: Arc<dyn QueueSnapshotStore>,
) -> AppConfig {
    AppConfig {
        providers,
        settings: Arc::clone(store) as Arc<dyn SettingsStore>,
        metadata_cache: Arc::clone(store) as Arc<dyn MetadataCache>,
        queue_snapshots,
        credentials,
        local_playlists: Arc::clone(store) as Arc<dyn LocalPlaylistStore>,
        library_index: Arc::clone(store) as Arc<dyn LibraryIndex>,
        output_backend: output,
        clock,
        measurement,
        notifier,
    }
}

pub(crate) fn simple_config(
    providers: ProviderRegistry,
    store: &Arc<SqliteStore>,
    credentials: Arc<dyn CredentialStore>,
    output: Arc<dyn OutputBackendFactory>,
    measurement: Measurement,
    notifier: Arc<dyn Notifier>,
) -> AppConfig {
    config(
        providers,
        store,
        credentials,
        output,
        Arc::new(SystemClock),
        measurement,
        notifier,
        Arc::clone(store) as Arc<dyn QueueSnapshotStore>,
    )
}

pub(crate) async fn wait_event<F>(receiver: &mut EventReceiver, predicate: F) -> Event
where
    F: Fn(&Event) -> bool,
{
    let mut seen = Vec::new();
    for _ in 0..1000 {
        let wait = tokio::time::timeout(EVENT_TIMEOUT, receiver.recv()).await;
        let event = match wait {
            Ok(Some(event)) => event,
            Ok(None) => panic!("event channel closed; seen={seen:?}"),
            Err(elapsed) => panic!("event within timeout ({elapsed:?}); seen={seen:?}"),
        };
        if predicate(&event) {
            return event;
        }
        if seen.len() < 40 {
            seen.push(event);
        }
    }
    panic!("expected event was not received; seen={seen:?}");
}

pub(crate) async fn wait_ready(receiver: &mut EventReceiver) -> Vec<Event> {
    let mut before = Vec::new();
    for _ in 0..100 {
        let event = tokio::time::timeout(EVENT_TIMEOUT, receiver.recv())
            .await
            .expect("ready event within timeout")
            .expect("event channel open");
        if event == Event::Ready {
            return before;
        }
        before.push(event);
    }
    panic!("core never emitted Ready");
}

pub(crate) async fn render_ready(handle: &TestOutputHandle, frames: usize) -> Vec<f32> {
    for _ in 0..1000 {
        match handle.render(frames) {
            Ok(samples) => return samples,
            Err(_) => sleep(Duration::from_millis(2)).await,
        }
    }
    panic!("output stream never opened");
}

pub(crate) async fn wait_until<F>(condition: F)
where
    F: Fn() -> bool,
{
    for _ in 0..1000 {
        if condition() {
            return;
        }
        sleep(Duration::from_millis(5)).await;
    }
    panic!("condition never became true");
}

pub(crate) fn item_with_title(item: &QueueItem, title: &str) -> QueueItem {
    let mut copy = item.clone();
    title.clone_into(&mut copy.title);
    copy
}

pub(crate) fn queue_snapshot(
    items: Vec<QueueItem>,
    current_index: Option<usize>,
    position_ms: u64,
) -> QueueSnapshot {
    QueueSnapshot {
        version: deezly_domain::snapshot::QUEUE_SNAPSHOT_VERSION,
        items,
        current_index,
        position_ms,
        shuffle: false,
        repeat: RepeatMode::Off,
    }
}

pub(crate) fn file_contains(directory: &Path, needle: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Ok(text) = std::fs::read_to_string(&path)
                && text.contains(needle)
            {
                return true;
            }
        } else if path.is_dir() && file_contains(&path, needle) {
            return true;
        }
    }
    false
}
