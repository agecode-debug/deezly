//! Application core: single-owner supervisor actor, playback orchestration,
//! persistence, cache, settings and measurement wiring (ADR 0003, M4).
//!
//! [`AppCore::spawn`] starts one supervisor task on the current Tokio runtime.
//! The interface sends [`Command`] values through a non-blocking [`AppHandle`]
//! (bounded channel, capacity [`COMMAND_CAPACITY`]), receives [`Event`] values
//! from a bounded channel (capacity [`EVENT_CAPACITY`]), reads an immutable
//! [`ViewModel`] snapshot, and is woken by an injected [`Notifier`]. Playback
//! resolves audio through the provider port and drives `deezly-audio` with
//! cancellation on track change, seek, sign-out and quit. Persistence debounces
//! queue snapshots (at most one write per two seconds, flushed on pause, seek
//! and quit) and writes the playback position every five seconds while
//! playing. Errors become events with localisation keys; authentication
//! expiry goes through [`SessionService`] with no automatic retry.

use std::fmt;
use std::future::pending;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant as StdInstant};

use deezly_audio::{
    AudioError, AudioPipeline, CpalBackend, MediaSource, OutputBackend, PipelineConfig,
    PipelineEvent, PipelineHandle, PipelineState,
};
use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::error::{ProviderError, ProviderErrorKind};
use deezly_domain::ids::{PlaylistId, ProviderId, TrackId};
use deezly_domain::model::{Account, Playlist, RepeatMode};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::playback::{Playback, PlaybackState};
use deezly_domain::provider::MusicProvider;
use deezly_domain::queue::Queue;
use deezly_domain::snapshot::{QueueItem, QueueSnapshot};
use deezly_domain::store::{
    CacheEntityKind, CacheFreshness, CachePolicy, LibraryFolder, LibraryIndex, LocalPlaylistStore,
    MetadataCache, QueueSnapshotStore, SettingsStore, StoreError,
};
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::cache::MetadataCacheService;
use crate::clock::Clock;
use crate::measure::{FrameStats, Measurement};
use crate::presentation::{
    ERROR_KEY_CREDENTIAL, ERROR_KEY_PROVIDER_UNAVAILABLE, ERROR_KEY_QUEUE_INDEX, ERROR_KEY_STORE,
    error_message_key,
};
use crate::providers::ProviderRegistry;
use crate::session::{SessionAction, SessionService, SignOutError, remove_provider_items};
use crate::settings::{AppSettings, SettingKey, SettingsService};

/// Capacity of the bounded command channel (ADR 0003).
pub const COMMAND_CAPACITY: usize = 64;
/// Capacity of the bounded event channel (ADR 0003).
pub const EVENT_CAPACITY: usize = 256;
/// Debounce delay for queue snapshot writes after queue changes.
pub const SNAPSHOT_DEBOUNCE: Duration = Duration::from_secs(2);
/// Interval between playback position snapshot writes while playing.
pub const POSITION_WRITE_INTERVAL: Duration = Duration::from_secs(5);
/// Display refresh interval while playing (4 Hz progress refresh only).
pub const PROGRESS_REFRESH_INTERVAL: Duration = Duration::from_millis(250);

/// Callback invoked after the view changes or an event is emitted.
pub trait Notifier: Send + Sync {
    /// Requests a repaint or wake-up from the interface.
    fn notify(&self);
}

/// Notifier that does nothing (tests and headless use).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn notify(&self) {}
}

/// Factory creating the output backend for each playback pipeline.
pub trait OutputBackendFactory: Send + Sync {
    /// Creates a fresh output backend.
    fn create(&self) -> Box<dyn OutputBackend>;
}

/// Production factory using the macOS default output device through cpal.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpalOutputFactory;

impl OutputBackendFactory for CpalOutputFactory {
    fn create(&self) -> Box<dyn OutputBackend> {
        Box::new(CpalBackend::new())
    }
}

/// Error returned when the core cannot be started or a command cannot be sent.
#[derive(Debug, thiserror::Error)]
pub enum AppCoreError {
    /// No Tokio runtime is active on the calling thread.
    #[error("app core requires an active Tokio runtime")]
    RuntimeUnavailable,
}

/// Non-blocking command send failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandSendError {
    /// The bounded command channel is full; the command was not queued.
    #[error("command queue is full")]
    Full,
    /// The supervisor actor has stopped.
    #[error("app core is closed")]
    Closed,
}

/// Search and browse requests handled through providers and the cache service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseRequest {
    /// Reads the signed-in account profile.
    Account,
    /// Reads public artist metadata.
    Artist(deezly_domain::ids::ArtistId),
    /// Reads public album metadata.
    Album(deezly_domain::ids::AlbumId),
    /// Reads public track metadata.
    Track(TrackId),
    /// Reads public playlist metadata.
    Playlist(PlaylistId),
    /// Reads one page of playlist tracks.
    PlaylistTracks {
        /// Playlist identifier.
        id: PlaylistId,
        /// Opaque pagination cursor.
        cursor: Option<Cursor>,
    },
    /// Searches the catalogue; search pages are never cached.
    Search {
        /// Search query.
        query: String,
        /// Opaque pagination cursor.
        cursor: Option<Cursor>,
    },
    /// Reads one page of the signed-in account playlists; never cached.
    AccountPlaylists {
        /// Opaque pagination cursor.
        cursor: Option<Cursor>,
    },
    /// Reads one page of the signed-in account favourites; never cached.
    Favourites {
        /// Opaque pagination cursor.
        cursor: Option<Cursor>,
    },
}

/// Result of a browse request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseResult {
    /// Signed-in account profile.
    Account(Account),
    /// Public artist metadata.
    Artist(deezly_domain::model::Artist),
    /// Public album metadata.
    Album(deezly_domain::model::Album),
    /// Public track metadata.
    Track(deezly_domain::model::Track),
    /// Public playlist metadata.
    Playlist(Playlist),
    /// One page of playlist tracks.
    PlaylistTracks(Page<deezly_domain::model::Track>),
    /// Search result page with its query.
    Search {
        /// Query that produced the page.
        query: String,
        /// Result page.
        page: Page<deezly_domain::model::SearchItem>,
    },
    /// One page of account playlists.
    AccountPlaylists(Page<Playlist>),
    /// One page of account favourites.
    Favourites(Page<deezly_domain::model::Track>),
}

/// Account-scoped write result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountChange {
    /// A playlist was created in the signed-in account.
    PlaylistCreated(Playlist),
    /// A playlist was renamed in the signed-in account.
    PlaylistUpdated(Playlist),
    /// A playlist was deleted from the signed-in account.
    PlaylistDeleted(PlaylistId),
    /// A favourite flag changed in the signed-in account.
    FavouriteChanged {
        /// Track whose flag changed.
        track_id: TrackId,
        /// New favourite state.
        favourite: bool,
    },
}

/// Commands accepted by the supervisor actor.
#[derive(Debug)]
pub enum Command {
    /// Starts or resumes the current queue item.
    Play,
    /// Selects a queue index and starts it from position zero.
    PlayIndex(usize),
    /// Pauses playback, flushing the queue snapshot.
    Pause,
    /// Resumes playback or restarts the restored paused item.
    Resume,
    /// Seeks the current item, cancelling pending work.
    Seek(u64),
    /// Skips to the next queue item.
    Next,
    /// Skips to the previous queue item.
    Previous,
    /// Stops playback and unloads the current item.
    Stop,
    /// Retries the current item after a paused-error state.
    Retry,
    /// Selects an audio quality identifier, or clears it with `None`.
    SetQuality(Option<String>),
    /// Appends an item to the queue.
    QueueAdd(QueueItem),
    /// Appends an item to the queue and starts it.
    QueuePlayItem(QueueItem),
    /// Removes a queue item by index.
    QueueRemove(usize),
    /// Moves a queue item to a new index.
    QueueReorder {
        /// Current index.
        from: usize,
        /// Target index.
        to: usize,
    },
    /// Clears the queue and stops playback.
    QueueClear,
    /// Enables or disables shuffle.
    SetShuffle(bool),
    /// Sets the repeat mode.
    SetRepeat(RepeatMode),
    /// Validates and writes one setting.
    SetSetting {
        /// Setting key.
        key: SettingKey,
        /// Raw value validated by the settings service.
        value: String,
    },
    /// Deletes every metadata cache row and reports reclaimed bytes.
    ClearCache,
    /// Signs in a provider using a credential entered by the listener.
    SignIn {
        /// Provider identifier.
        provider_id: String,
        /// Credential bytes (redacted in debug output, never logged).
        credential: SecretBytes,
    },
    /// Signs out of the Deezer provider and purges its cache rows.
    SignOut,
    /// Searches or browses through a provider.
    Browse {
        /// Provider identifier.
        provider_id: String,
        /// Browse request.
        request: BrowseRequest,
    },
    /// Creates a playlist in a signed-in account.
    PlaylistCreate {
        /// Provider identifier.
        provider_id: String,
        /// Playlist title.
        title: String,
    },
    /// Renames a playlist in a signed-in account.
    PlaylistUpdate {
        /// Provider identifier.
        provider_id: String,
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// New title.
        title: String,
    },
    /// Deletes a playlist from a signed-in account.
    PlaylistDelete {
        /// Provider identifier.
        provider_id: String,
        /// Playlist identifier.
        playlist_id: PlaylistId,
    },
    /// Adds or removes a track in the signed-in account favourites.
    SetAccountFavourite {
        /// Provider identifier.
        provider_id: String,
        /// Track identifier.
        track_id: TrackId,
        /// Desired favourite state.
        favourite: bool,
    },
    /// Lists local playlists.
    LocalPlaylists,
    /// Lists the track identifiers of a local playlist.
    LocalPlaylistTracks(PlaylistId),
    /// Creates a local playlist.
    LocalPlaylistCreate(String),
    /// Renames a local playlist.
    LocalPlaylistRename {
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// New title.
        title: String,
    },
    /// Deletes a local playlist.
    LocalPlaylistDelete(PlaylistId),
    /// Appends a track to a local playlist.
    LocalPlaylistAddTrack {
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// Track identifier.
        track_id: TrackId,
    },
    /// Removes a track from a local playlist.
    LocalPlaylistRemoveTrack {
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// Track identifier.
        track_id: TrackId,
    },
    /// Moves a track inside a local playlist.
    LocalPlaylistReorderTrack {
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// Track identifier.
        track_id: TrackId,
        /// New zero-based position.
        new_index: usize,
    },
    /// Lists registered local library folders.
    LocalFolders,
    /// Scans and registers a local library folder.
    LocalFolderAdd(PathBuf),
    /// Removes a registered local library folder.
    LocalFolderRemove(String),
    /// Rescans a local library folder.
    LocalFolderRescan(PathBuf),
    /// Reports the first presented UI frame (measurement only).
    ReportFirstFrame,
    /// Reports frame statistics from the UI (measurement only).
    ReportFrameStats(FrameStats),
    /// Flushes persistence and shuts the core down.
    Quit,
}

/// Events emitted by the supervisor actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Startup work finished; controls may be enabled.
    Ready,
    /// The queue changed.
    QueueChanged,
    /// The current queue item changed.
    TrackChanged {
        /// New current item.
        current: Option<QueueItem>,
    },
    /// Playback state or position changed.
    PlaybackStateChanged {
        /// New state.
        state: PlaybackState,
        /// Position in milliseconds.
        position_ms: u64,
        /// Known duration in milliseconds.
        duration_ms: Option<u64>,
    },
    /// First sound of the current pipeline.
    FirstSound {
        /// Item that started playing.
        item: QueueItem,
    },
    /// A seek was applied or requested.
    Seeked {
        /// New position in milliseconds.
        position_ms: u64,
    },
    /// Provider, audio, command, or validation failure with a localisation key.
    Error {
        /// Localisation key describing the failure.
        message_key: &'static str,
        /// Whether a manual retry action is available.
        retryable: bool,
    },
    /// Local store failure with a localisation key.
    StoreError {
        /// Localisation key describing the failure.
        message_key: &'static str,
    },
    /// Sign-in is required after an authentication expiry.
    AuthRequired {
        /// True only for the first expiry of the current cycle.
        prompt: bool,
        /// True when the stored credential was deleted.
        credential_deleted: bool,
    },
    /// Settings changed.
    SettingsChanged,
    /// Cache rows were cleared and reclaimed.
    CacheCleared {
        /// Number of deleted rows.
        removed_entries: u64,
        /// Payload bytes reclaimed.
        reclaimed_bytes: u64,
    },
    /// A saved queue was restored at startup.
    QueueRestored {
        /// Number of items removed because their provider was unavailable.
        unavailable_removed: usize,
    },
    /// A browse request completed.
    BrowseLoaded {
        /// Provider that served the request.
        provider_id: String,
        /// Result payload.
        result: BrowseResult,
        /// True when stale cached metadata was shown after a failed refresh.
        stale: bool,
    },
    /// An account-scoped write completed.
    AccountChanged {
        /// Provider identifier.
        provider_id: String,
        /// Completed change.
        change: AccountChange,
    },
    /// Local playlists were listed.
    LocalPlaylistsLoaded {
        /// Local playlists.
        playlists: Vec<Playlist>,
    },
    /// Local playlist tracks were listed.
    LocalPlaylistTracksLoaded {
        /// Playlist identifier.
        playlist_id: PlaylistId,
        /// Track identifiers in playlist order.
        track_ids: Vec<TrackId>,
    },
    /// A local playlist changed.
    LocalPlaylistsChanged,
    /// Registered local folders were listed.
    LocalFoldersLoaded {
        /// Folders in registration order.
        folders: Vec<LibraryFolder>,
    },
    /// A local folder was scanned.
    LocalFolderScanned {
        /// Scan report.
        report: deezly_provider_local::ScanReport,
    },
    /// A local folder was removed from the index.
    LocalFolderRemoved {
        /// Folder identifier.
        folder_id: String,
    },
    /// A provider session was opened.
    SignedIn {
        /// Provider identifier.
        provider_id: String,
        /// Signed-in account.
        account: Account,
    },
    /// The Deezer provider signed out.
    SignedOut {
        /// Provider identifier.
        provider_id: String,
    },
    /// The core finished shutting down.
    Shutdown,
}

/// Error state shown in the view model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewModelError {
    /// Localisation key.
    pub message_key: &'static str,
    /// Whether a manual retry action is available.
    pub retryable: bool,
}

/// Immutable view-model snapshot read by the interface.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewModel {
    /// True after startup work finished.
    pub ready: bool,
    /// Current playback state.
    pub playback_state: PlaybackState,
    /// Current position in milliseconds.
    pub position_ms: u64,
    /// Known current track duration in milliseconds.
    pub duration_ms: Option<u64>,
    /// Queue items in play order.
    pub queue: Vec<QueueItem>,
    /// Current queue index.
    pub current_index: Option<usize>,
    /// Whether shuffle is enabled.
    pub shuffle: bool,
    /// Repeat mode.
    pub repeat: RepeatMode,
    /// Selected audio quality identifier.
    pub quality: Option<String>,
    /// Playback volume between 0 and 1.
    pub volume: f32,
    /// Listener settings.
    pub settings: AppSettings,
    /// Last playback error shown as paused-error state.
    pub error: Option<ViewModelError>,
    /// Signed-in account, when present.
    pub account: Option<Account>,
    /// Provider of the signed-in account.
    pub signed_in_provider: Option<String>,
}

impl Default for ViewModel {
    fn default() -> Self {
        Self {
            ready: false,
            playback_state: PlaybackState::Stopped,
            position_ms: 0,
            duration_ms: None,
            queue: Vec::new(),
            current_index: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            quality: None,
            volume: AppSettings::default().volume,
            settings: AppSettings::default(),
            error: None,
            account: None,
            signed_in_provider: None,
        }
    }
}

/// Non-blocking handle to the supervisor actor.
#[derive(Clone)]
pub struct AppHandle {
    command_tx: mpsc::Sender<Command>,
    view: watch::Receiver<ViewModel>,
    measurement_enabled: bool,
}

impl fmt::Debug for AppHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppHandle")
            .field("measurement_enabled", &self.measurement_enabled)
            .finish_non_exhaustive()
    }
}

impl AppHandle {
    /// Queues a command without waiting; returns immediately.
    pub fn try_send(&self, command: Command) -> Result<(), CommandSendError> {
        match self.command_tx.try_send(command) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(CommandSendError::Full),
            Err(TrySendError::Closed(_)) => Err(CommandSendError::Closed),
        }
    }

    /// Queues a command, waiting for capacity when the channel is full.
    ///
    /// The interface uses [`Self::try_send`] and never awaits this method.
    pub async fn send(&self, command: Command) -> Result<(), CommandSendError> {
        self.command_tx
            .send(command)
            .await
            .map_err(|_| CommandSendError::Closed)
    }

    /// Returns the latest immutable view-model snapshot.
    #[must_use]
    pub fn view_model(&self) -> ViewModel {
        self.view.borrow().clone()
    }

    /// Subscribes to view-model changes.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<ViewModel> {
        self.view.clone()
    }

    /// Returns whether NFR-003 measurement is enabled.
    #[must_use]
    pub const fn measurement_enabled(&self) -> bool {
        self.measurement_enabled
    }

    /// Reports the first presented UI frame; ignored when measurement is off.
    pub fn report_first_frame(&self) {
        let _ = self.try_send(Command::ReportFirstFrame);
    }

    /// Reports UI frame statistics; ignored when measurement is off.
    pub fn report_frame_stats(&self, stats: FrameStats) {
        let _ = self.try_send(Command::ReportFrameStats(stats));
    }
}

/// Bounded event receiver polled by the interface each frame.
pub struct EventReceiver {
    rx: mpsc::Receiver<Event>,
}

impl fmt::Debug for EventReceiver {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventReceiver")
            .finish_non_exhaustive()
    }
}

impl EventReceiver {
    /// Receives the next event, waiting until one is available.
    pub async fn recv(&mut self) -> Option<Event> {
        self.rx.recv().await
    }

    /// Receives an event without waiting; returns `None` when none is ready.
    #[must_use]
    pub fn try_recv(&mut self) -> Option<Event> {
        self.rx.try_recv().ok()
    }
}

/// Dependencies injected into the application core.
pub struct AppConfig {
    /// Registered providers.
    pub providers: ProviderRegistry,
    /// Settings store port.
    pub settings: Arc<dyn SettingsStore>,
    /// Metadata cache port.
    pub metadata_cache: Arc<dyn MetadataCache>,
    /// Queue snapshot store port.
    pub queue_snapshots: Arc<dyn QueueSnapshotStore>,
    /// Credential store port (session cleanup and sign-in).
    pub credentials: Arc<dyn CredentialStore>,
    /// Local playlist store port.
    pub local_playlists: Arc<dyn LocalPlaylistStore>,
    /// Local library index port.
    pub library_index: Arc<dyn LibraryIndex>,
    /// Output backend factory for playback pipelines.
    pub output_backend: Arc<dyn OutputBackendFactory>,
    /// Wall clock for cache maintenance.
    pub clock: Arc<dyn Clock>,
    /// Measurement sink owner.
    pub measurement: Measurement,
    /// Repaint notifier.
    pub notifier: Arc<dyn Notifier>,
}

impl fmt::Debug for AppConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppConfig")
            .field("providers", &self.providers)
            .finish_non_exhaustive()
    }
}

/// Entry point creating the supervisor actor on the current Tokio runtime.
#[derive(Debug)]
pub struct AppCore;

impl AppCore {
    /// Starts the supervisor actor and returns its handle and event receiver.
    ///
    /// Startup (settings load, queue restore, daily cache cleanup) runs in the
    /// actor task; [`Event::Ready`] is emitted when controls may be enabled.
    pub fn spawn(config: AppConfig) -> Result<(AppHandle, EventReceiver), AppCoreError> {
        let _runtime =
            tokio::runtime::Handle::try_current().map_err(|_| AppCoreError::RuntimeUnavailable)?;
        let AppConfig {
            providers,
            settings,
            metadata_cache,
            queue_snapshots,
            credentials,
            local_playlists,
            library_index,
            output_backend,
            clock,
            measurement,
            notifier,
        } = config;
        let mut measurement = measurement;
        measurement.start();
        let measurement_enabled = measurement.is_enabled();
        let (command_tx, command_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        let initial = ViewModel::default();
        let settings_service = SettingsService::new(Arc::clone(&settings));
        let cache = Arc::new(MetadataCacheService::new(
            metadata_cache,
            settings,
            CachePolicy::standard(),
            Arc::clone(&clock),
        ));
        let session = SessionService::new(Arc::clone(&credentials), Arc::clone(&queue_snapshots));
        let (view_tx, view_rx) = watch::channel(initial);
        let actor = Actor {
            providers,
            settings_service,
            cache,
            queue_snapshots,
            credentials,
            local_playlists,
            library_index,
            output_backend,
            clock,
            measurement,
            notifier,
            session,
            view_tx,
            event_tx,
            internal_tx,
            settings: AppSettings::default(),
            queue: Queue::new(),
            playback: Playback::new(),
            quality: None,
            volume: AppSettings::default().volume,
            error: None,
            account: None,
            signed_in_provider: None,
            pipeline: None,
            loading: false,
            generation: 0,
            play_token: CancellationToken::new(),
            browse_token: CancellationToken::new(),
            browse_request: 0,
            snapshot_deadline: None,
            progress_deadline: None,
            position_deadline: None,
            command_started: None,
            ready: false,
        };
        tokio::spawn(actor.run(command_rx, internal_rx));
        Ok((
            AppHandle {
                command_tx,
                view: view_rx,
                measurement_enabled,
            },
            EventReceiver { rx: event_rx },
        ))
    }
}

struct StartInfo {
    source: &'static str,
    format: String,
    threshold_ms: u64,
    duration_ms: Option<u64>,
}

struct ActivePipeline {
    item: QueueItem,
    handle: PipelineHandle,
    source: &'static str,
    format: String,
    threshold_ms: u64,
    first_sound: bool,
    measured_started: bool,
    pending_seek_ms: Option<u64>,
}

impl ActivePipeline {
    fn position_ms(&self) -> u64 {
        self.pending_seek_ms.unwrap_or_else(|| {
            u64::try_from(self.handle.position().as_millis()).unwrap_or(u64::MAX)
        })
    }
}

enum InternalEvent {
    PipelineStarted {
        generation: u64,
        item: QueueItem,
        handle: Box<PipelineHandle>,
        info: StartInfo,
    },
    PipelineStartFailed {
        generation: u64,
        error: AudioError,
    },
    ResolveFailed {
        generation: u64,
        error: ProviderError,
    },
    Pipeline {
        generation: u64,
        event: PipelineEvent,
    },
    BrowseReady {
        request_id: u64,
        provider_id: String,
        result: Result<(BrowseResult, bool, Option<ProviderErrorKind>), ProviderError>,
    },
    SignInDone {
        request_id: u64,
        provider_id: String,
        result: Result<Account, OperationError>,
    },
    OperationDone {
        provider_id: Option<String>,
        result: Result<OperationOutcome, OperationError>,
    },
}

enum OperationOutcome {
    PlaylistCreated(Playlist),
    PlaylistUpdated(Playlist),
    PlaylistDeleted(PlaylistId),
    FavouriteChanged { track_id: TrackId, favourite: bool },
    SignedIn(Account),
    LocalPlaylists(Vec<Playlist>),
    LocalPlaylistTracks(PlaylistId, Vec<TrackId>),
    LocalPlaylistsChanged,
    LocalFolders(Vec<LibraryFolder>),
    LocalFolderScanned(deezly_provider_local::ScanReport),
    LocalFolderRemoved(String),
}

enum OperationError {
    Store(StoreError),
    Provider(ProviderError),
    Credential(CredentialError),
}

struct Actor {
    providers: ProviderRegistry,
    settings_service: SettingsService,
    cache: Arc<MetadataCacheService>,
    queue_snapshots: Arc<dyn QueueSnapshotStore>,
    credentials: Arc<dyn CredentialStore>,
    local_playlists: Arc<dyn LocalPlaylistStore>,
    library_index: Arc<dyn LibraryIndex>,
    output_backend: Arc<dyn OutputBackendFactory>,
    clock: Arc<dyn Clock>,
    measurement: Measurement,
    notifier: Arc<dyn Notifier>,
    session: SessionService,
    view_tx: watch::Sender<ViewModel>,
    event_tx: mpsc::Sender<Event>,
    internal_tx: mpsc::UnboundedSender<InternalEvent>,
    settings: AppSettings,
    queue: Queue,
    playback: Playback,
    quality: Option<String>,
    volume: f32,
    error: Option<ViewModelError>,
    account: Option<Account>,
    signed_in_provider: Option<String>,
    pipeline: Option<ActivePipeline>,
    loading: bool,
    generation: u64,
    play_token: CancellationToken,
    browse_token: CancellationToken,
    browse_request: u64,
    snapshot_deadline: Option<Instant>,
    progress_deadline: Option<Instant>,
    position_deadline: Option<Instant>,
    command_started: Option<StdInstant>,
    ready: bool,
}

async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline).await,
        None => pending::<()>().await,
    }
}

impl Actor {
    async fn run(
        mut self,
        mut command_rx: mpsc::Receiver<Command>,
        mut internal_rx: mpsc::UnboundedReceiver<InternalEvent>,
    ) {
        self.initialize().await;
        loop {
            let snapshot_deadline = self.snapshot_deadline;
            let progress_deadline = self.progress_deadline;
            let position_deadline = self.position_deadline;
            tokio::select! {
                command = command_rx.recv() => {
                    if let Some(command) = command {
                        if self.handle_command(command).await {
                            break;
                        }
                    } else {
                        self.shutdown().await;
                        break;
                    }
                }
                internal = internal_rx.recv() => {
                    if let Some(event) = internal {
                        self.handle_internal(event).await;
                    }
                }
                () = wait_until(snapshot_deadline) => {
                    self.snapshot_deadline = None;
                    self.flush_snapshot().await;
                }
                () = wait_until(progress_deadline) => {
                    self.tick_progress();
                }
                () = wait_until(position_deadline) => {
                    self.tick_position().await;
                }
            }
        }
    }

    async fn initialize(&mut self) {
        match self.settings_service.load().await {
            Ok(settings) => {
                self.quality.clone_from(&settings.quality);
                self.volume = settings.volume;
                self.settings = settings;
            }
            Err(error) => {
                tracing::warn!(%error, "settings load failed; using defaults");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
        self.restore_queue().await;
        match self.cache.cleanup_if_due().await {
            Ok(Some(result)) => {
                tracing::info!(
                    removed_entries = result.removed_entries,
                    reclaimed_bytes = result.reclaimed_bytes,
                    "metadata cache daily cleanup finished"
                );
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "metadata cache cleanup failed");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
        self.ready = true;
        self.publish();
        self.emit(Event::Ready).await;
        self.measurement.ready();
    }

    async fn restore_queue(&mut self) {
        let snapshot = match self.queue_snapshots.load_queue_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                tracing::warn!(%error, "queue snapshot load failed; starting empty");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
                None
            }
        };
        let Some(snapshot) = snapshot else {
            return;
        };
        let original_current = snapshot.current_index;
        let mut items = Vec::with_capacity(snapshot.items.len());
        let mut kept_current = None;
        for (index, item) in snapshot.items.iter().enumerate() {
            if self.providers.entry(&item.provider_id).is_some() {
                if Some(index) == original_current {
                    kept_current = Some(items.len());
                }
                items.push(item.clone());
            }
        }
        let dropped = snapshot.items.len().saturating_sub(items.len());
        let current_removed = original_current.is_some() && kept_current.is_none();
        let cleaned = QueueSnapshot {
            version: snapshot.version,
            items,
            current_index: kept_current,
            position_ms: if current_removed {
                0
            } else {
                snapshot.position_ms
            },
            shuffle: snapshot.shuffle,
            repeat: snapshot.repeat,
        };
        match Queue::from_snapshot(cleaned) {
            Ok(queue) => {
                self.queue = queue;
                if !self.queue.is_empty() {
                    self.playback = Playback::new();
                    let _ = self.playback.play(None);
                    let _ = self.playback.pause();
                    let position = if current_removed {
                        0
                    } else {
                        snapshot.position_ms
                    };
                    if position > 0 {
                        let _ = self.playback.seek(position);
                    }
                }
                if dropped > 0 {
                    self.persist_current_snapshot().await;
                }
                self.emit(Event::QueueRestored {
                    unavailable_removed: dropped,
                })
                .await;
            }
            Err(error) => {
                tracing::warn!(%error, "queue snapshot invalid; starting empty");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
    }

    fn view_model(&self) -> ViewModel {
        ViewModel {
            ready: self.ready,
            playback_state: self.playback.state(),
            position_ms: self.playback.position_ms(),
            duration_ms: self.playback.duration_ms(),
            queue: self.queue.items().to_vec(),
            current_index: self.queue.current_index(),
            shuffle: self.queue.shuffle_enabled(),
            repeat: self.queue.repeat(),
            quality: self.quality.clone(),
            volume: self.volume,
            settings: self.settings.clone(),
            error: self.error,
            account: self.account.clone(),
            signed_in_provider: self.signed_in_provider.clone(),
        }
    }

    fn publish(&self) {
        let model = self.view_model();
        let changed = self.view_tx.borrow().clone() != model;
        if changed {
            self.view_tx.send_replace(model);
            self.notifier.notify();
        }
    }

    async fn emit(&self, event: Event) {
        if self.event_tx.send(event).await.is_ok() {
            self.notifier.notify();
        }
    }

    fn current_position_ms(&self) -> u64 {
        if let Some(active) = &self.pipeline
            && !active.first_sound
        {
            let from_pipeline = active.position_ms();
            if from_pipeline > 0 {
                return from_pipeline;
            }
        }
        self.playback.position_ms()
    }

    fn mark_command_started(&mut self) {
        self.command_started = if self.measurement.is_enabled() {
            Some(StdInstant::now())
        } else {
            None
        };
    }

    async fn handle_command(&mut self, command: Command) -> bool {
        match command {
            Command::Play
            | Command::PlayIndex(_)
            | Command::Pause
            | Command::Resume
            | Command::Seek(_)
            | Command::Next
            | Command::Previous
            | Command::Stop
            | Command::Retry
            | Command::SetQuality(_) => self.handle_transport(command).await,
            Command::QueueAdd(_)
            | Command::QueuePlayItem(_)
            | Command::QueueRemove(_)
            | Command::QueueReorder { .. }
            | Command::QueueClear
            | Command::SetShuffle(_)
            | Command::SetRepeat(_) => self.handle_queue(command).await,
            Command::SetSetting { key, value } => self.handle_setting(key, value).await,
            Command::ClearCache => self.handle_clear_cache().await,
            Command::SignIn {
                provider_id,
                credential,
            } => self.handle_sign_in(provider_id, credential).await,
            Command::SignOut => self.handle_sign_out().await,
            Command::Browse {
                provider_id,
                request,
            } => self.handle_browse(provider_id, request).await,
            Command::PlaylistCreate { .. }
            | Command::PlaylistUpdate { .. }
            | Command::PlaylistDelete { .. }
            | Command::SetAccountFavourite { .. } => self.handle_account_write(command).await,
            Command::LocalPlaylists
            | Command::LocalPlaylistTracks(_)
            | Command::LocalPlaylistCreate(_)
            | Command::LocalPlaylistRename { .. }
            | Command::LocalPlaylistDelete(_)
            | Command::LocalPlaylistAddTrack { .. }
            | Command::LocalPlaylistRemoveTrack { .. }
            | Command::LocalPlaylistReorderTrack { .. } => self.handle_local_playlist(command),
            Command::LocalFolders
            | Command::LocalFolderAdd(_)
            | Command::LocalFolderRemove(_)
            | Command::LocalFolderRescan(_) => self.handle_local_folder(command),
            Command::ReportFirstFrame => {
                self.measurement.first_frame();
                false
            }
            Command::ReportFrameStats(stats) => {
                self.measurement.frame_stats(&stats);
                false
            }
            Command::Quit => {
                self.shutdown().await;
                true
            }
        }
    }

    fn cancel_playback_work(&mut self) {
        self.play_token.cancel();
        self.play_token = CancellationToken::new();
        self.browse_token.cancel();
        self.browse_token = CancellationToken::new();
        self.browse_request = self.browse_request.wrapping_add(1);
    }

    async fn stop_pipeline(&mut self) -> bool {
        self.progress_deadline = None;
        self.position_deadline = None;
        self.loading = false;
        let Some(active) = self.pipeline.take() else {
            return false;
        };
        if active.measured_started {
            self.measurement
                .track_ended(active.source, active.item.track_id.as_str());
        }
        let handle = active.handle;
        let _ = tokio::task::spawn_blocking(move || handle.stop()).await;
        true
    }

    fn invalidate_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.play_token.cancel();
        self.play_token = CancellationToken::new();
    }

    async fn start_current(&mut self, start_ms: u64) {
        self.cancel_playback_work();
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        self.error = None;
        let Some(item) = self.queue.current().cloned() else {
            let _ = self.playback.stop();
            self.publish();
            return;
        };
        self.mark_command_started();
        self.playback = Playback::new();
        let _ = self.playback.play(None);
        if start_ms > 0 {
            let _ = self.playback.seek(start_ms);
        }
        let generation = self.generation;
        let token = self.play_token.clone();
        let Some(entry) = self.providers.entry(&item.provider_id) else {
            self.enter_error_state(ERROR_KEY_PROVIDER_UNAVAILABLE, false)
                .await;
            return;
        };
        let provider = Arc::clone(&entry.provider);
        let provider_id = item.provider_id.clone();
        let quality = self.quality.clone();
        let volume = self.volume;
        let output = Arc::clone(&self.output_backend);
        let internal_tx = self.internal_tx.clone();
        self.loading = true;
        let item_for_task = item.clone();
        self.publish();
        self.emit(Event::TrackChanged {
            current: Some(item),
        })
        .await;
        tokio::spawn(async move {
            let resolved = provider
                .resolve_audio(&item_for_task.track_id, quality.as_deref(), &token)
                .await;
            if token.is_cancelled() {
                return;
            }
            let source = match resolved {
                Ok(source) => source,
                Err(error) => {
                    let _ = internal_tx.send(InternalEvent::ResolveFailed { generation, error });
                    return;
                }
            };
            let blocking_tx = internal_tx.clone();
            let blocking_token = token.clone();
            let runtime = tokio::runtime::Handle::current();
            let started = tokio::task::spawn_blocking(move || {
                start_audio_pipeline(
                    PipelineRequest {
                        source,
                        provider_id,
                        volume,
                        runtime,
                        token: blocking_token,
                        internal_tx: blocking_tx,
                        generation,
                    },
                    output.as_ref(),
                )
            })
            .await;
            match started {
                Ok(Ok((handle, info))) => {
                    let _ = internal_tx.send(InternalEvent::PipelineStarted {
                        generation,
                        item: item_for_task,
                        handle: Box::new(handle),
                        info,
                    });
                }
                Ok(Err(error)) => {
                    let _ =
                        internal_tx.send(InternalEvent::PipelineStartFailed { generation, error });
                }
                Err(error) => {
                    let _ = internal_tx.send(InternalEvent::PipelineStartFailed {
                        generation,
                        error: AudioError::unavailable(format!("audio start task failed: {error}")),
                    });
                }
            }
        });
    }

    async fn handle_transport(&mut self, command: Command) -> bool {
        match command {
            Command::Play => self.command_play().await,
            Command::PlayIndex(index) => self.command_play_index(index).await,
            Command::Pause => self.command_pause().await,
            Command::Resume => self.command_resume().await,
            Command::Seek(position) => self.command_seek(position).await,
            Command::Next => self.command_skip(true).await,
            Command::Previous => self.command_skip(false).await,
            Command::Stop => self.command_stop().await,
            Command::Retry => self.command_retry().await,
            Command::SetQuality(quality) => self.command_set_quality(quality).await,
            _ => false,
        }
    }

    async fn command_play(&mut self) -> bool {
        if self.playback.state() == PlaybackState::Playing && self.pipeline.is_some() {
            return false;
        }
        if self.playback.state() == PlaybackState::Paused
            && self.pipeline.is_some()
            && self.error.is_none()
        {
            return self.resume_pipeline().await;
        }
        if self.queue.current().is_none() {
            return false;
        }
        let start = if self.playback.state() == PlaybackState::Paused {
            self.playback.position_ms()
        } else {
            0
        };
        self.start_current(start).await;
        false
    }

    async fn command_play_index(&mut self, index: usize) -> bool {
        if let Err(error) = self.queue.select(index) {
            tracing::warn!(%error, "queue selection rejected");
            self.emit(Event::Error {
                message_key: ERROR_KEY_QUEUE_INDEX,
                retryable: false,
            })
            .await;
            return false;
        }
        self.schedule_snapshot_debounce();
        self.publish();
        self.emit(Event::QueueChanged).await;
        self.start_current(0).await;
        false
    }

    async fn resume_pipeline(&mut self) -> bool {
        let Some(active) = self.pipeline.as_ref() else {
            return false;
        };
        if let Err(error) = active.handle.resume() {
            let key = error_message_key(error.kind());
            self.enter_error_state(key, is_retryable(error.kind()))
                .await;
            return false;
        }
        let _ = self.playback.resume();
        self.error = None;
        self.arm_timers();
        self.publish();
        self.emit_state().await;
        false
    }

    async fn command_pause(&mut self) -> bool {
        if self.playback.state() != PlaybackState::Playing {
            return false;
        }
        self.cancel_browse();
        if let Some(active) = self.pipeline.as_ref() {
            let position = active.position_ms();
            let _ = self.playback.seek(position);
            if let Err(error) = active.handle.pause() {
                let key = error_message_key(error.kind());
                self.enter_error_state(key, is_retryable(error.kind()))
                    .await;
                return false;
            }
        } else if self.loading {
            self.invalidate_generation();
            self.loading = false;
        }
        let _ = self.playback.pause();
        self.progress_deadline = None;
        self.position_deadline = None;
        self.flush_snapshot().await;
        self.publish();
        self.emit_state().await;
        false
    }

    async fn command_resume(&mut self) -> bool {
        if self.playback.state() != PlaybackState::Paused {
            return false;
        }
        if self.pipeline.is_some() && self.error.is_none() {
            return self.resume_pipeline().await;
        }
        if self.queue.current().is_none() {
            return false;
        }
        let start = self.playback.position_ms();
        self.start_current(start).await;
        false
    }

    async fn command_seek(&mut self, target_ms: u64) -> bool {
        self.cancel_browse();
        let seek_result = if let Some(active) = self.pipeline.as_mut() {
            let clamped = self
                .playback
                .duration_ms()
                .map_or(target_ms, |duration| target_ms.min(duration));
            let target = Duration::from_millis(clamped);
            let result = active.handle.seek(target);
            if result.is_ok() {
                active.pending_seek_ms = Some(clamped);
            }
            Some(result)
        } else {
            None
        };
        match seek_result {
            Some(Err(error)) => {
                let key = error_message_key(error.kind());
                self.enter_error_state(key, is_retryable(error.kind()))
                    .await;
                return false;
            }
            Some(Ok(())) => {
                let _ = self.playback.seek(target_ms);
                let position = self.playback.position_ms();
                self.flush_snapshot().await;
                self.publish();
                self.emit(Event::Seeked {
                    position_ms: position,
                })
                .await;
                return false;
            }
            None => {}
        }
        if self.loading {
            self.start_current(target_ms).await;
            return false;
        }
        if self.queue.current().is_none() {
            return false;
        }
        if matches!(
            self.playback.state(),
            PlaybackState::Paused | PlaybackState::Playing
        ) {
            let _ = self.playback.seek(target_ms);
            let position = self.playback.position_ms();
            self.flush_snapshot().await;
            self.publish();
            self.emit(Event::Seeked {
                position_ms: position,
            })
            .await;
        }
        false
    }

    async fn command_skip(&mut self, forward: bool) -> bool {
        let next = if forward {
            self.queue.skip_next()
        } else {
            self.queue.skip_previous()
        };
        let Some(_) = next else {
            return false;
        };
        self.schedule_snapshot_debounce();
        self.start_current(0).await;
        false
    }

    async fn command_stop(&mut self) -> bool {
        self.cancel_playback_work();
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        let _ = self.playback.stop();
        self.error = None;
        self.flush_snapshot().await;
        self.publish();
        self.emit_state().await;
        false
    }

    async fn command_retry(&mut self) -> bool {
        if self.queue.current().is_none() {
            return false;
        }
        let start = if self.error.is_some() {
            self.playback.position_ms()
        } else {
            0
        };
        self.start_current(start).await;
        false
    }

    async fn command_set_quality(&mut self, quality: Option<String>) -> bool {
        let result = self.settings_service.set_quality(quality.as_deref()).await;
        match result {
            Ok(()) => {
                self.quality = quality;
                self.settings.quality.clone_from(&self.quality);
                if self.loading {
                    let position = self.playback.position_ms();
                    self.start_current(position).await;
                }
                self.publish();
                self.emit(Event::SettingsChanged).await;
            }
            Err(error) => self.emit_settings_error(&error).await,
        }
        false
    }

    async fn handle_queue(&mut self, command: Command) -> bool {
        match command {
            Command::QueueAdd(item) => {
                self.queue.add(item);
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
            }
            Command::QueuePlayItem(item) => {
                self.queue.add(item);
                let index = self.queue.len().saturating_sub(1);
                let _ = self.queue.select(index);
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
                self.start_current(0).await;
            }
            Command::QueueRemove(index) => self.command_queue_remove(index).await,
            Command::QueueReorder { from, to } => match self.queue.reorder(from, to) {
                Ok(()) => {
                    self.schedule_snapshot_debounce();
                    self.publish();
                    self.emit(Event::QueueChanged).await;
                }
                Err(error) => {
                    tracing::warn!(%error, "queue reorder rejected");
                    self.emit(Event::Error {
                        message_key: ERROR_KEY_QUEUE_INDEX,
                        retryable: false,
                    })
                    .await;
                }
            },
            Command::QueueClear => {
                self.queue.clear();
                self.cancel_playback_work();
                self.invalidate_generation();
                let _ = self.stop_pipeline().await;
                let _ = self.playback.stop();
                self.error = None;
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
                self.emit_state().await;
            }
            Command::SetShuffle(enabled) => {
                let seed = self.clock.now_unix_seconds().unsigned_abs() ^ self.generation;
                self.queue.set_shuffle(enabled, seed);
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
            }
            Command::SetRepeat(mode) => {
                self.queue.set_repeat(mode);
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
            }
            _ => {}
        }
        false
    }

    async fn command_queue_remove(&mut self, index: usize) {
        let was_current = self.queue.current_index() == Some(index);
        match self.queue.remove(index) {
            Ok(_) => {
                if was_current {
                    self.cancel_playback_work();
                    self.invalidate_generation();
                    let _ = self.stop_pipeline().await;
                    let _ = self.playback.stop();
                    self.error = None;
                }
                self.schedule_snapshot_debounce();
                self.publish();
                self.emit(Event::QueueChanged).await;
                if was_current {
                    self.emit(Event::TrackChanged {
                        current: self.queue.current().cloned(),
                    })
                    .await;
                    self.emit_state().await;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "queue remove rejected");
                self.emit(Event::Error {
                    message_key: ERROR_KEY_QUEUE_INDEX,
                    retryable: false,
                })
                .await;
            }
        }
    }

    async fn handle_setting(&mut self, key: SettingKey, value: String) -> bool {
        match self.settings_service.set(key, &value).await {
            Ok(()) => {
                match self.settings_service.load().await {
                    Ok(settings) => {
                        self.settings = settings;
                        self.volume = self.settings.volume;
                        self.quality.clone_from(&self.settings.quality);
                        if let Some(active) = self.pipeline.as_ref() {
                            let _ = active.handle.set_volume(self.volume);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "settings reload failed");
                        self.emit_settings_error(&error.into()).await;
                        return false;
                    }
                }
                self.publish();
                self.emit(Event::SettingsChanged).await;
            }
            Err(error) => self.emit_settings_error(&error).await,
        }
        false
    }

    async fn emit_settings_error(&self, error: &crate::settings::SettingsError) {
        match error {
            crate::settings::SettingsError::Invalid { .. } => {
                self.emit(Event::Error {
                    message_key: crate::presentation::ERROR_KEY_SETTING_INVALID,
                    retryable: false,
                })
                .await;
            }
            crate::settings::SettingsError::Store(_) => {
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
    }

    async fn handle_clear_cache(&self) -> bool {
        match self.cache.clear_cache().await {
            Ok(result) => {
                self.emit(Event::CacheCleared {
                    removed_entries: result.removed_entries,
                    reclaimed_bytes: result.reclaimed_bytes,
                })
                .await;
            }
            Err(error) => {
                tracing::warn!(%error, "cache clear failed");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
        false
    }

    async fn handle_sign_in(&mut self, provider_id: String, credential: SecretBytes) -> bool {
        let Some(entry) = self.providers.entry(&provider_id) else {
            self.emit(Event::Error {
                message_key: ERROR_KEY_PROVIDER_UNAVAILABLE,
                retryable: false,
            })
            .await;
            return false;
        };
        let provider = Arc::clone(&entry.provider);
        self.cancel_browse();
        let request_id = self.browse_request;
        let token = self.browse_token.clone();
        let internal_tx = self.internal_tx.clone();
        let credentials = Arc::clone(&self.credentials);
        let id_for_task = provider_id.clone();
        tokio::spawn(async move {
            let result = provider
                .authenticate(credential_text(&credential), &token)
                .await;
            if token.is_cancelled() {
                return;
            }
            let result = match result {
                Ok(account) => {
                    let key = CredentialKey::new(
                        ProviderId::new(id_for_task.as_str()),
                        CredentialKind::SessionCookie,
                    );
                    let stored =
                        credentials.store(&key, &SecretBytes::new(credential.expose().to_vec()));
                    if token.is_cancelled() {
                        if stored.is_ok() {
                            let _ = credentials.delete(&key);
                        }
                        return;
                    }
                    match stored {
                        Ok(()) => Ok(account),
                        Err(error) => Err(OperationError::Credential(error)),
                    }
                }
                Err(error) => Err(OperationError::Provider(error)),
            };
            let _ = internal_tx.send(InternalEvent::SignInDone {
                request_id,
                provider_id: id_for_task,
                result,
            });
        });
        false
    }

    async fn handle_sign_out(&mut self) -> bool {
        self.cancel_playback_work();
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        let _ = self.playback.stop();
        self.error = None;
        let deezer_id = self.providers.deezer().id().to_owned();
        let session_result = self.session.sign_out(self.providers.deezer()).await;
        if let Err(error) = &session_result {
            self.emit_sign_out_error(error).await;
        }
        match self.cache.purge_provider(&deezer_id).await {
            Ok(result) => {
                tracing::info!(
                    removed_entries = result.removed_entries,
                    reclaimed_bytes = result.reclaimed_bytes,
                    "purged provider cache on sign-out"
                );
            }
            Err(error) => {
                tracing::warn!(%error, "provider cache purge failed");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
        self.remove_provider_from_queue(&deezer_id).await;
        self.account = None;
        self.signed_in_provider = None;
        self.publish();
        self.emit_state().await;
        self.emit(Event::SignedOut {
            provider_id: deezer_id,
        })
        .await;
        false
    }

    async fn emit_sign_out_error(&self, error: &SignOutError) {
        match error {
            SignOutError::Credential(_) => {
                self.emit(Event::Error {
                    message_key: ERROR_KEY_CREDENTIAL,
                    retryable: false,
                })
                .await;
            }
            SignOutError::Store(_) => {
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
        }
    }

    async fn remove_provider_from_queue(&mut self, provider_id: &str) {
        let snapshot = self.queue.snapshot(self.playback.position_ms());
        let cleaned = remove_provider_items(&snapshot, provider_id);
        self.queue = Queue::from_snapshot(cleaned.clone()).unwrap_or_default();
        if cleaned.items.is_empty() {
            match self.queue_snapshots.clear_queue_snapshot().await {
                Ok(()) => {}
                Err(error) => {
                    tracing::warn!(%error, "queue snapshot clear failed");
                    self.emit(Event::StoreError {
                        message_key: ERROR_KEY_STORE,
                    })
                    .await;
                }
            }
        } else {
            match self.queue_snapshots.save_queue_snapshot(&cleaned).await {
                Ok(()) => {}
                Err(error) => {
                    tracing::warn!(%error, "queue snapshot save failed");
                    self.emit(Event::StoreError {
                        message_key: ERROR_KEY_STORE,
                    })
                    .await;
                }
            }
        }
        self.snapshot_deadline = None;
    }

    fn cancel_browse(&mut self) {
        self.browse_token.cancel();
        self.browse_token = CancellationToken::new();
        self.browse_request = self.browse_request.wrapping_add(1);
    }

    async fn handle_browse(&mut self, provider_id: String, request: BrowseRequest) -> bool {
        let Some(provider) = self
            .providers
            .entry(&provider_id)
            .map(|entry| Arc::clone(&entry.provider))
        else {
            self.emit(Event::Error {
                message_key: ERROR_KEY_PROVIDER_UNAVAILABLE,
                retryable: false,
            })
            .await;
            return false;
        };
        self.cancel_browse();
        let request_id = self.browse_request;
        let token = self.browse_token.clone();
        let cache = Arc::clone(&self.cache);
        let internal_tx = self.internal_tx.clone();
        tokio::spawn(async move {
            let result = execute_browse(provider, cache, &provider_id, request, &token).await;
            let _ = internal_tx.send(InternalEvent::BrowseReady {
                request_id,
                provider_id,
                result,
            });
        });
        false
    }

    async fn handle_account_write(&self, command: Command) -> bool {
        let Some((provider_id, future_command)) = account_write_parts(command) else {
            return false;
        };
        let Some(entry) = self.providers.entry(&provider_id) else {
            self.emit(Event::Error {
                message_key: ERROR_KEY_PROVIDER_UNAVAILABLE,
                retryable: false,
            })
            .await;
            return false;
        };
        let provider = Arc::clone(&entry.provider);
        let token = self.browse_token.child_token();
        let internal_tx = self.internal_tx.clone();
        let id_for_task = provider_id.clone();
        tokio::spawn(async move {
            let result = execute_account_write(provider, future_command, &token).await;
            let _ = internal_tx.send(InternalEvent::OperationDone {
                provider_id: Some(id_for_task),
                result,
            });
        });
        false
    }

    fn handle_local_playlist(&self, command: Command) -> bool {
        let internal_tx = self.internal_tx.clone();
        let store = Arc::clone(&self.local_playlists);
        tokio::spawn(async move {
            let result = execute_local_playlist(store, command).await;
            let _ = internal_tx.send(InternalEvent::OperationDone {
                provider_id: None,
                result,
            });
        });
        false
    }

    fn handle_local_folder(&self, command: Command) -> bool {
        let internal_tx = self.internal_tx.clone();
        let token = self.browse_token.child_token();
        let index = Arc::clone(&self.library_index);
        let local = Arc::clone(self.providers.local());
        tokio::spawn(async move {
            let result = execute_local_folder(local, index, command, &token).await;
            let _ = internal_tx.send(InternalEvent::OperationDone {
                provider_id: None,
                result,
            });
        });
        false
    }

    fn schedule_snapshot_debounce(&mut self) {
        self.snapshot_deadline = Some(Instant::now() + SNAPSHOT_DEBOUNCE);
    }

    async fn flush_snapshot(&mut self) {
        self.snapshot_deadline = None;
        self.persist_current_snapshot().await;
    }

    async fn persist_current_snapshot(&self) {
        let result = if self.queue.is_empty() {
            self.queue_snapshots.clear_queue_snapshot().await
        } else {
            let snapshot = self.queue.snapshot(self.current_position_ms());
            self.queue_snapshots.save_queue_snapshot(&snapshot).await
        };
        if let Err(error) = result {
            tracing::warn!(%error, "queue snapshot write failed");
            self.emit(Event::StoreError {
                message_key: ERROR_KEY_STORE,
            })
            .await;
        }
    }

    fn arm_timers(&mut self) {
        let now = Instant::now();
        self.progress_deadline = Some(now + PROGRESS_REFRESH_INTERVAL);
        if self.position_deadline.is_none() {
            self.position_deadline = Some(now + POSITION_WRITE_INTERVAL);
        }
    }

    fn tick_progress(&mut self) {
        let Some(active) = self.pipeline.as_ref() else {
            self.progress_deadline = None;
            return;
        };
        if self.playback.state() != PlaybackState::Playing {
            self.progress_deadline = None;
            return;
        }
        let position = active.position_ms();
        let _ = self.playback.seek(position);
        self.progress_deadline = Some(Instant::now() + PROGRESS_REFRESH_INTERVAL);
        self.publish();
    }

    async fn tick_position(&mut self) {
        if self.pipeline.is_none() || self.playback.state() != PlaybackState::Playing {
            self.position_deadline = None;
            return;
        }
        self.persist_current_snapshot().await;
        self.position_deadline = Some(Instant::now() + POSITION_WRITE_INTERVAL);
    }

    async fn handle_internal(&mut self, event: InternalEvent) {
        match event {
            InternalEvent::PipelineStarted {
                generation,
                item,
                handle,
                info,
            } => {
                self.on_pipeline_started(generation, item, handle, info)
                    .await;
            }
            InternalEvent::PipelineStartFailed { generation, error } => {
                if generation == self.generation && !self.play_token.is_cancelled() {
                    let key = error_message_key(error.kind());
                    self.enter_error_state(key, is_retryable(error.kind()))
                        .await;
                }
            }
            InternalEvent::ResolveFailed { generation, error } => {
                if generation == self.generation && !self.play_token.is_cancelled() {
                    self.on_resolve_failed(error).await;
                }
            }
            InternalEvent::Pipeline { generation, event } => {
                if generation == self.generation {
                    self.on_pipeline_event(event).await;
                }
            }
            InternalEvent::BrowseReady {
                request_id,
                provider_id,
                result,
            } => {
                if request_id == self.browse_request {
                    self.on_browse_ready(provider_id, result).await;
                }
            }
            InternalEvent::SignInDone {
                request_id,
                provider_id,
                result,
            } => {
                if request_id == self.browse_request {
                    self.on_operation_done(
                        Some(provider_id),
                        result.map(OperationOutcome::SignedIn),
                    )
                    .await;
                }
            }
            InternalEvent::OperationDone {
                provider_id,
                result,
            } => self.on_operation_done(provider_id, result).await,
        }
    }

    async fn on_pipeline_started(
        &mut self,
        generation: u64,
        item: QueueItem,
        handle: Box<PipelineHandle>,
        info: StartInfo,
    ) {
        if generation != self.generation || self.play_token.is_cancelled() {
            let handle = *handle;
            let _ = tokio::task::spawn_blocking(move || handle.stop()).await;
            return;
        }
        self.measurement
            .track_started(info.source, item.track_id.as_str());
        let position = self.playback.position_ms();
        let duration_ms = info.duration_ms;
        self.playback = Playback::new();
        let _ = self.playback.play(duration_ms);
        if position > 0 {
            let _ = self.playback.seek(position);
        }
        let start_ms = if position > 0 {
            duration_ms.map_or(position, |duration| position.min(duration))
        } else {
            0
        };
        let active = ActivePipeline {
            item,
            handle: *handle,
            source: info.source,
            format: info.format,
            threshold_ms: info.threshold_ms,
            first_sound: false,
            measured_started: true,
            pending_seek_ms: (start_ms > 0).then_some(start_ms),
        };
        if start_ms > 0
            && let Err(error) = active.handle.seek(Duration::from_millis(start_ms))
        {
            self.pipeline = Some(active);
            let key = error_message_key(error.kind());
            self.enter_error_state(key, is_retryable(error.kind()))
                .await;
            return;
        }
        self.pipeline = Some(active);
        self.loading = false;
        self.error = None;
        self.arm_timers();
        self.publish();
    }

    async fn on_resolve_failed(&mut self, error: ProviderError) {
        let key = error_message_key(error.kind());
        let retryable = is_retryable(error.kind());
        self.loading = false;
        if error.kind() == ProviderErrorKind::AuthExpired {
            self.handle_auth_expired(&error).await;
            let _ = self.playback.pause();
            self.error = Some(ViewModelError {
                message_key: key,
                retryable: false,
            });
            self.publish();
            self.emit(Event::Error {
                message_key: key,
                retryable: false,
            })
            .await;
            self.emit_state().await;
            return;
        }
        self.enter_error_state(key, retryable).await;
    }

    async fn handle_auth_expired(&self, error: &ProviderError) {
        match self
            .session
            .on_provider_error(self.providers.deezer(), error)
        {
            Ok(SessionAction::SignInRequired {
                credential_deleted,
                prompt,
            }) => {
                self.emit(Event::AuthRequired {
                    prompt,
                    credential_deleted,
                })
                .await;
            }
            Ok(SessionAction::None) => {}
            Err(_) => {
                self.emit(Event::Error {
                    message_key: ERROR_KEY_CREDENTIAL,
                    retryable: false,
                })
                .await;
            }
        }
    }

    async fn enter_error_state(&mut self, message_key: &'static str, retryable: bool) {
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        self.loading = false;
        match self.playback.state() {
            PlaybackState::Playing => {
                let _ = self.playback.pause();
            }
            PlaybackState::Stopped if self.queue.current().is_some() => {
                let _ = self.playback.play(None);
                let _ = self.playback.pause();
            }
            PlaybackState::Stopped | PlaybackState::Paused => {}
        }
        self.error = Some(ViewModelError {
            message_key,
            retryable,
        });
        self.publish();
        self.emit(Event::Error {
            message_key,
            retryable,
        })
        .await;
        self.emit_state().await;
    }

    async fn on_pipeline_event(&mut self, event: PipelineEvent) {
        match event {
            PipelineEvent::FirstSound => self.on_first_sound().await,
            PipelineEvent::StateChanged(state) => self.on_pipeline_state(state).await,
            PipelineEvent::Seeked { position } => {
                let position_ms = u64::try_from(position.as_millis()).unwrap_or(u64::MAX);
                let accepted = match self.pipeline.as_mut() {
                    Some(active) => match active.pending_seek_ms {
                        Some(target) if target == position_ms => {
                            active.pending_seek_ms = None;
                            true
                        }
                        Some(_) => false,
                        None => true,
                    },
                    None => true,
                };
                if accepted
                    && matches!(
                        self.playback.state(),
                        PlaybackState::Playing | PlaybackState::Paused
                    )
                {
                    let _ = self.playback.seek(position_ms);
                    self.publish();
                }
            }
            PipelineEvent::TrackEnded => self.on_track_ended().await,
            PipelineEvent::Error(error) => {
                let key = error_message_key(error.kind());
                let retryable = is_retryable(error.kind());
                if error.kind() == ProviderErrorKind::AuthExpired {
                    let provider_error = error.into_provider_error();
                    self.handle_auth_expired(&provider_error).await;
                    self.enter_error_state(key, false).await;
                } else {
                    self.enter_error_state(key, retryable).await;
                }
            }
        }
    }

    async fn on_first_sound(&mut self) {
        let Some(active) = self.pipeline.as_mut() else {
            return;
        };
        if active.first_sound {
            return;
        }
        active.first_sound = true;
        let source = active.source;
        let format = active.format.clone();
        let threshold_ms = active.threshold_ms;
        let item = active.item.clone();
        let duration = self.command_started.map_or(0, |started| {
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
        });
        self.measurement
            .first_sound(source, &format, duration, threshold_ms);
        self.publish();
        self.emit(Event::FirstSound { item }).await;
    }

    async fn on_pipeline_state(&mut self, state: PipelineState) {
        match state {
            PipelineState::Playing => {
                if self.playback.state() == PlaybackState::Paused {
                    let _ = self.playback.resume();
                }
                self.error = None;
                self.arm_timers();
                self.publish();
                self.emit_state().await;
            }
            PipelineState::Paused => {
                if self.playback.state() == PlaybackState::Playing {
                    let _ = self.playback.pause();
                    self.progress_deadline = None;
                    self.position_deadline = None;
                    self.publish();
                    self.emit_state().await;
                }
            }
            PipelineState::DeviceUnavailable => {
                if self.playback.state() == PlaybackState::Playing {
                    let _ = self.playback.pause();
                }
                self.progress_deadline = None;
                self.position_deadline = None;
                self.error = Some(ViewModelError {
                    message_key: crate::presentation::ERROR_KEY_UNAVAILABLE,
                    retryable: true,
                });
                self.publish();
                self.emit(Event::Error {
                    message_key: crate::presentation::ERROR_KEY_UNAVAILABLE,
                    retryable: true,
                })
                .await;
                self.emit_state().await;
            }
        }
    }

    async fn on_track_ended(&mut self) {
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        let Some(_next) = self.queue.finish_current() else {
            let _ = self.playback.stop();
            self.error = None;
            self.schedule_snapshot_debounce();
            self.publish();
            self.emit_state().await;
            return;
        };
        self.schedule_snapshot_debounce();
        self.start_current(0).await;
    }

    fn emit_state(&self) -> impl std::future::Future<Output = ()> + '_ {
        let event = Event::PlaybackStateChanged {
            state: self.playback.state(),
            position_ms: self.playback.position_ms(),
            duration_ms: self.playback.duration_ms(),
        };
        self.emit(event)
    }

    async fn on_browse_ready(
        &self,
        provider_id: String,
        result: Result<(BrowseResult, bool, Option<ProviderErrorKind>), ProviderError>,
    ) {
        match result {
            Ok((result, stale, refresh_error)) => {
                if refresh_error == Some(ProviderErrorKind::AuthExpired) {
                    let error = ProviderError::auth_expired(io::Error::other(
                        "cached metadata refresh failed with an expired session",
                    ));
                    self.handle_auth_expired(&error).await;
                }
                self.emit(Event::BrowseLoaded {
                    provider_id,
                    result,
                    stale,
                })
                .await;
            }
            Err(error) => self.emit_provider_error(&error).await,
        }
    }

    async fn emit_provider_error(&self, error: &ProviderError) {
        let key = error_message_key(error.kind());
        if error.kind() == ProviderErrorKind::AuthExpired {
            self.handle_auth_expired(error).await;
            self.emit(Event::Error {
                message_key: key,
                retryable: false,
            })
            .await;
        } else {
            self.emit(Event::Error {
                message_key: key,
                retryable: is_retryable(error.kind()),
            })
            .await;
        }
    }

    async fn on_operation_done(
        &mut self,
        provider_id: Option<String>,
        result: Result<OperationOutcome, OperationError>,
    ) {
        match result {
            Ok(outcome) => self.on_operation_outcome(provider_id, outcome).await,
            Err(OperationError::Store(error)) => {
                tracing::warn!(%error, "local store operation failed");
                self.emit(Event::StoreError {
                    message_key: ERROR_KEY_STORE,
                })
                .await;
            }
            Err(OperationError::Credential(error)) => {
                tracing::warn!(%error, "credential operation failed");
                self.emit(Event::Error {
                    message_key: ERROR_KEY_CREDENTIAL,
                    retryable: false,
                })
                .await;
            }
            Err(OperationError::Provider(error)) => {
                self.emit_provider_error(&error).await;
            }
        }
    }

    async fn on_operation_outcome(
        &mut self,
        provider_id: Option<String>,
        outcome: OperationOutcome,
    ) {
        match outcome {
            OperationOutcome::PlaylistCreated(playlist) => {
                self.emit_account_change(provider_id, AccountChange::PlaylistCreated(playlist))
                    .await;
            }
            OperationOutcome::PlaylistUpdated(playlist) => {
                self.emit_account_change(provider_id, AccountChange::PlaylistUpdated(playlist))
                    .await;
            }
            OperationOutcome::PlaylistDeleted(playlist_id) => {
                self.emit_account_change(provider_id, AccountChange::PlaylistDeleted(playlist_id))
                    .await;
            }
            OperationOutcome::FavouriteChanged {
                track_id,
                favourite,
            } => {
                self.emit_account_change(
                    provider_id,
                    AccountChange::FavouriteChanged {
                        track_id,
                        favourite,
                    },
                )
                .await;
            }
            OperationOutcome::SignedIn(account) => {
                if let Some(id) = provider_id {
                    self.signed_in_provider = Some(id.clone());
                    self.account = Some(account.clone());
                    self.session.mark_signed_in();
                    let _ = self.settings_service.set_last_provider(&id).await;
                    self.settings.last_provider = Some(id.clone());
                    self.publish();
                    self.emit(Event::SettingsChanged).await;
                    self.emit(Event::SignedIn {
                        provider_id: id,
                        account,
                    })
                    .await;
                }
            }
            OperationOutcome::LocalPlaylists(playlists) => {
                self.emit(Event::LocalPlaylistsLoaded { playlists }).await;
            }
            OperationOutcome::LocalPlaylistTracks(playlist_id, track_ids) => {
                self.emit(Event::LocalPlaylistTracksLoaded {
                    playlist_id,
                    track_ids,
                })
                .await;
            }
            OperationOutcome::LocalPlaylistsChanged => {
                self.emit(Event::LocalPlaylistsChanged).await;
            }
            OperationOutcome::LocalFolders(folders) => {
                self.emit(Event::LocalFoldersLoaded { folders }).await;
            }
            OperationOutcome::LocalFolderScanned(report) => {
                self.emit(Event::LocalFolderScanned { report }).await;
            }
            OperationOutcome::LocalFolderRemoved(folder_id) => {
                self.emit(Event::LocalFolderRemoved { folder_id }).await;
            }
        }
    }

    async fn emit_account_change(&self, provider_id: Option<String>, change: AccountChange) {
        if let Some(provider_id) = provider_id {
            self.emit(Event::AccountChanged {
                provider_id,
                change,
            })
            .await;
        }
    }

    async fn shutdown(&mut self) {
        self.cancel_playback_work();
        if self.playback.state() == PlaybackState::Playing
            && let Some(active) = self.pipeline.as_ref()
        {
            let position = active.position_ms();
            let _ = self.playback.seek(position);
        }
        self.invalidate_generation();
        let _ = self.stop_pipeline().await;
        self.flush_snapshot().await;
        self.emit(Event::Shutdown).await;
    }
}

fn credential_text(credential: &SecretBytes) -> &str {
    std::str::from_utf8(credential.expose()).unwrap_or_default()
}

fn account_write_parts(command: Command) -> Option<(String, AccountWrite)> {
    match command {
        Command::PlaylistCreate { provider_id, title } => {
            Some((provider_id, AccountWrite::PlaylistCreate(title)))
        }
        Command::PlaylistUpdate {
            provider_id,
            playlist_id,
            title,
        } => Some((
            provider_id,
            AccountWrite::PlaylistUpdate { playlist_id, title },
        )),
        Command::PlaylistDelete {
            provider_id,
            playlist_id,
        } => Some((provider_id, AccountWrite::PlaylistDelete(playlist_id))),
        Command::SetAccountFavourite {
            provider_id,
            track_id,
            favourite,
        } => Some((
            provider_id,
            AccountWrite::SetFavourite {
                track_id,
                favourite,
            },
        )),
        _ => None,
    }
}

enum AccountWrite {
    PlaylistCreate(String),
    PlaylistUpdate {
        playlist_id: PlaylistId,
        title: String,
    },
    PlaylistDelete(PlaylistId),
    SetFavourite {
        track_id: TrackId,
        favourite: bool,
    },
}

struct PipelineRequest {
    source: deezly_domain::provider::AudioSource,
    provider_id: String,
    volume: f32,
    runtime: tokio::runtime::Handle,
    token: CancellationToken,
    internal_tx: mpsc::UnboundedSender<InternalEvent>,
    generation: u64,
}

fn start_audio_pipeline(
    request: PipelineRequest,
    output: &dyn OutputBackendFactory,
) -> Result<(PipelineHandle, StartInfo), AudioError> {
    let PipelineRequest {
        source,
        provider_id,
        volume,
        runtime,
        token,
        internal_tx,
        generation,
    } = request;
    let (audio_tx, audio_rx) = std::sync::mpsc::channel();
    thread::Builder::new()
        .name("deezly-audio-events".to_owned())
        .spawn(move || {
            while let Ok(event) = audio_rx.recv() {
                if internal_tx
                    .send(InternalEvent::Pipeline { generation, event })
                    .is_err()
                {
                    break;
                }
            }
        })
        .map_err(|error| {
            AudioError::unavailable(format!("cannot start audio event bridge: {error}"))
        })?;
    let media = MediaSource::from_audio_source(source, runtime, &token);
    let source_kind = if provider_id == "deezer" {
        "deezer"
    } else {
        "local"
    };
    let mut config = if source_kind == "deezer" {
        PipelineConfig::network()
    } else {
        PipelineConfig::local()
    };
    config.initial_volume = volume;
    let handle = AudioPipeline::start(media, config, output.create(), audio_tx)?;
    let info = handle.info();
    let format = format!(
        "{} {}Hz {}ch",
        info.container, info.sample_rate, info.channels
    );
    let threshold_ms = if source_kind == "deezer" { 1_000 } else { 250 };
    let duration_ms = info
        .duration
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX));
    Ok((
        handle,
        StartInfo {
            source: source_kind,
            format,
            threshold_ms,
            duration_ms,
        },
    ))
}

const fn is_retryable(kind: ProviderErrorKind) -> bool {
    matches!(
        kind,
        ProviderErrorKind::Network
            | ProviderErrorKind::Unavailable
            | ProviderErrorKind::RateLimited
    )
}

async fn execute_browse(
    provider: Arc<dyn MusicProvider>,
    cache: Arc<MetadataCacheService>,
    provider_id: &str,
    request: BrowseRequest,
    token: &CancellationToken,
) -> Result<(BrowseResult, bool, Option<ProviderErrorKind>), ProviderError> {
    match request {
        BrowseRequest::Account => provider
            .account(token)
            .await
            .map(|account| (BrowseResult::Account(account), false, None)),
        BrowseRequest::Artist(id) => fetch_cached(
            &cache,
            provider,
            provider_id,
            CacheEntityKind::Artist,
            id.as_str(),
            token,
            |provider, token, id| async move {
                provider
                    .artist(&deezly_domain::ids::ArtistId::new(id), &token)
                    .await
            },
        )
        .await
        .map(|(artist, stale, refresh_error)| (BrowseResult::Artist(artist), stale, refresh_error)),
        BrowseRequest::Album(id) => fetch_cached(
            &cache,
            provider,
            provider_id,
            CacheEntityKind::Album,
            id.as_str(),
            token,
            |provider, token, id| async move {
                provider
                    .album(&deezly_domain::ids::AlbumId::new(id), &token)
                    .await
            },
        )
        .await
        .map(|(album, stale, refresh_error)| (BrowseResult::Album(album), stale, refresh_error)),
        BrowseRequest::Track(id) => fetch_cached(
            &cache,
            provider,
            provider_id,
            CacheEntityKind::Track,
            id.as_str(),
            token,
            |provider, token, id| async move { provider.track(&TrackId::new(id), &token).await },
        )
        .await
        .map(|(track, stale, refresh_error)| (BrowseResult::Track(track), stale, refresh_error)),
        BrowseRequest::Playlist(id) => {
            fetch_cached(
                &cache,
                provider,
                provider_id,
                CacheEntityKind::PublicPlaylist,
                id.as_str(),
                token,
                |provider, token, id| async move {
                    provider.playlist(&PlaylistId::new(id), &token).await
                },
            )
            .await
            .map(|(playlist, stale, refresh_error)| {
                (BrowseResult::Playlist(playlist), stale, refresh_error)
            })
        }
        BrowseRequest::PlaylistTracks { id, cursor } => provider
            .playlist_tracks(&id, cursor, token)
            .await
            .map(|page| (BrowseResult::PlaylistTracks(page), false, None)),
        BrowseRequest::Search { query, cursor } => provider
            .search(&query, cursor, token)
            .await
            .map(|page| (BrowseResult::Search { query, page }, false, None)),
        BrowseRequest::AccountPlaylists { cursor } => provider
            .account_playlists(cursor, token)
            .await
            .map(|page| (BrowseResult::AccountPlaylists(page), false, None)),
        BrowseRequest::Favourites { cursor } => provider
            .favourites(cursor, token)
            .await
            .map(|page| (BrowseResult::Favourites(page), false, None)),
    }
}

async fn fetch_cached<T, F, Fut>(
    cache: &MetadataCacheService,
    provider: Arc<dyn MusicProvider>,
    provider_id: &str,
    kind: CacheEntityKind,
    entity_id: &str,
    token: &CancellationToken,
    fetch_model: F,
) -> Result<(T, bool, Option<ProviderErrorKind>), ProviderError>
where
    T: serde::de::DeserializeOwned + serde::Serialize,
    F: FnOnce(Arc<dyn MusicProvider>, CancellationToken, String) -> Fut,
    Fut: std::future::Future<Output = Result<T, ProviderError>>,
{
    let fut = fetch_model(Arc::clone(&provider), token.clone(), entity_id.to_owned());
    let read = cache
        .read_through(provider_id, kind, entity_id, move || async move {
            let model = fut.await?;
            serde_json::to_string(&model)
                .map_err(|error| ProviderError::invalid_content(io::Error::other(error)))
        })
        .await?;
    let model: T = serde_json::from_str(&read.payload_json)
        .map_err(|error| ProviderError::invalid_content(io::Error::other(error)))?;
    let stale = read.freshness == CacheFreshness::Stale;
    Ok((model, stale, read.refresh_error))
}

async fn execute_account_write(
    provider: Arc<dyn MusicProvider>,
    write: AccountWrite,
    token: &CancellationToken,
) -> Result<OperationOutcome, OperationError> {
    let outcome = match write {
        AccountWrite::PlaylistCreate(title) => provider
            .playlist_create(&title, token)
            .await
            .map(OperationOutcome::PlaylistCreated),
        AccountWrite::PlaylistUpdate { playlist_id, title } => provider
            .playlist_update(&playlist_id, &title, token)
            .await
            .map(OperationOutcome::PlaylistUpdated),
        AccountWrite::PlaylistDelete(playlist_id) => provider
            .playlist_delete(&playlist_id, token)
            .await
            .map(|()| OperationOutcome::PlaylistDeleted(playlist_id)),
        AccountWrite::SetFavourite {
            track_id,
            favourite,
        } => provider
            .set_favourite(&track_id, favourite, token)
            .await
            .map(|()| OperationOutcome::FavouriteChanged {
                track_id,
                favourite,
            }),
    };
    outcome.map_err(OperationError::Provider)
}

async fn execute_local_playlist(
    store: Arc<dyn LocalPlaylistStore>,
    command: Command,
) -> Result<OperationOutcome, OperationError> {
    let result = match command {
        Command::LocalPlaylists => store
            .list_playlists()
            .await
            .map(OperationOutcome::LocalPlaylists),
        Command::LocalPlaylistTracks(playlist_id) => store
            .playlist_track_ids(&playlist_id)
            .await
            .map(|track_ids| OperationOutcome::LocalPlaylistTracks(playlist_id, track_ids)),
        Command::LocalPlaylistCreate(title) => store
            .create_playlist(&title)
            .await
            .map(|_| OperationOutcome::LocalPlaylistsChanged),
        Command::LocalPlaylistRename { playlist_id, title } => store
            .rename_playlist(&playlist_id, &title)
            .await
            .map(|_| OperationOutcome::LocalPlaylistsChanged),
        Command::LocalPlaylistDelete(playlist_id) => store
            .delete_playlist(&playlist_id)
            .await
            .map(|()| OperationOutcome::LocalPlaylistsChanged),
        Command::LocalPlaylistAddTrack {
            playlist_id,
            track_id,
        } => store
            .add_track(&playlist_id, &track_id)
            .await
            .map(|()| OperationOutcome::LocalPlaylistsChanged),
        Command::LocalPlaylistRemoveTrack {
            playlist_id,
            track_id,
        } => store
            .remove_track(&playlist_id, &track_id)
            .await
            .map(|()| OperationOutcome::LocalPlaylistsChanged),
        Command::LocalPlaylistReorderTrack {
            playlist_id,
            track_id,
            new_index,
        } => store
            .reorder_track(&playlist_id, &track_id, new_index)
            .await
            .map(|()| OperationOutcome::LocalPlaylistsChanged),
        _ => {
            return Err(OperationError::Store(StoreError::InvalidData(
                "local playlist command".to_owned(),
            )));
        }
    };
    result.map_err(OperationError::Store)
}

async fn execute_local_folder(
    local: Arc<deezly_provider_local::LocalProvider>,
    index: Arc<dyn LibraryIndex>,
    command: Command,
    token: &CancellationToken,
) -> Result<OperationOutcome, OperationError> {
    match command {
        Command::LocalFolders => index
            .list_folders()
            .await
            .map(OperationOutcome::LocalFolders)
            .map_err(OperationError::Store),
        Command::LocalFolderAdd(root) | Command::LocalFolderRescan(root) => local
            .scan_folder(&root, token)
            .await
            .map(OperationOutcome::LocalFolderScanned)
            .map_err(OperationError::Provider),
        Command::LocalFolderRemove(folder_id) => index
            .remove_folder(&folder_id)
            .await
            .map(|()| OperationOutcome::LocalFolderRemoved(folder_id))
            .map_err(OperationError::Store),
        _ => Err(OperationError::Store(StoreError::InvalidData(
            "local folder command".to_owned(),
        ))),
    }
}
