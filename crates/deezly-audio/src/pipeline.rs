//! Playback pipeline: decoder thread, tagged ring, controller and output callback (ADR 0003, ADR 0005).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use rtrb::{Consumer, Producer};
use tokio_util::sync::CancellationToken;

use crate::decode::{self, AudioInfo};
use crate::error::AudioError;
use crate::gain::{DEFAULT_RAMP_MS, GainRamp};
use crate::output::{
    OutputBackend, OutputConfig, OutputEvent, OutputRequest, OutputStream, RenderCallback,
};
use crate::resample::StreamResampler;
use crate::ring::{self, RingSample};
use crate::source::{MediaSource, ReadCancel};

/// Startup buffering threshold for local files (ADR 0003, ADR 0005).
pub const LOCAL_START_THRESHOLD: Duration = Duration::from_millis(250);

/// Startup buffering threshold for network streams (ADR 0003, ADR 0005).
pub const NETWORK_START_THRESHOLD: Duration = Duration::from_millis(1_000);

/// Pipeline configuration: startup threshold, initial gain, gain ramp duration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineConfig {
    /// Audio buffered before playback starts.
    pub start_threshold: Duration,
    /// Initial software gain in `0.0..=1.0` (clamped).
    pub initial_volume: f32,
    /// Duration of software gain ramps (play, pause, seek, volume changes).
    pub ramp_duration: Duration,
}

impl PipelineConfig {
    /// Configuration for local files: 250 ms threshold, full volume, 15 ms ramps.
    #[must_use]
    pub const fn local() -> Self {
        Self {
            start_threshold: LOCAL_START_THRESHOLD,
            initial_volume: 1.0,
            ramp_duration: Duration::from_millis(DEFAULT_RAMP_MS),
        }
    }

    /// Configuration for network streams: 1 s threshold, full volume, 15 ms ramps.
    #[must_use]
    pub const fn network() -> Self {
        Self {
            start_threshold: NETWORK_START_THRESHOLD,
            initial_volume: 1.0,
            ramp_duration: Duration::from_millis(DEFAULT_RAMP_MS),
        }
    }
}

/// Observable pipeline state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineState {
    /// Audio is playing (or buffering before first sound).
    Playing,
    /// Playback is paused by the user.
    Paused,
    /// No output device is available; playback resumes on a device change.
    DeviceUnavailable,
}

/// Events emitted by the pipeline controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineEvent {
    /// The startup threshold is buffered and playback has begun.
    FirstSound,
    /// The pipeline state changed.
    StateChanged(PipelineState),
    /// A seek finished in the decoder.
    Seeked {
        /// Requested target position.
        position: Duration,
    },
    /// The stream ended and the ring drained completely.
    TrackEnded,
    /// A fatal pipeline error; the pipeline stops and requires a manual retry.
    Error(AudioError),
}

struct Shared {
    active_generation: AtomicU32,
    gate_generation: AtomicU32,
    played_generation: AtomicU32,
    played_frames: AtomicU64,
    base_ms: AtomicU64,
    output_rate: AtomicU32,
    paused: AtomicBool,
    volume: AtomicU32,
    xruns: AtomicU64,
}

impl Shared {
    const fn new(volume: f32) -> Self {
        Self {
            active_generation: AtomicU32::new(1),
            gate_generation: AtomicU32::new(0),
            played_generation: AtomicU32::new(0),
            played_frames: AtomicU64::new(0),
            base_ms: AtomicU64::new(0),
            output_rate: AtomicU32::new(0),
            paused: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
            xruns: AtomicU64::new(0),
        }
    }

    fn target_volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    fn position_ms(&self) -> u64 {
        let base = self.base_ms.load(Ordering::Acquire);
        let active = self.active_generation.load(Ordering::Acquire);
        let played_generation = self.played_generation.load(Ordering::Acquire);
        if played_generation != active {
            return base;
        }
        let frames = self.played_frames.load(Ordering::Acquire);
        let rate = u64::from(self.output_rate.load(Ordering::Acquire).max(1));
        base.saturating_add(frames.saturating_mul(1_000) / rate)
    }
}

enum Control {
    Decoder(DecoderEvent),
    Output(OutputEvent),
    Command(PipelineCommand),
}

#[derive(Debug, Clone, Copy)]
enum PipelineCommand {
    Pause,
    Resume,
    Seek(Duration),
    Stop,
}

enum DecoderCommand {
    Setup {
        producer: Producer<RingSample>,
        output_rate: u32,
        output_channels: u16,
        threshold_samples: usize,
        generation: u32,
    },
    Seek {
        target: Duration,
        generation: u32,
    },
    Reconfigure {
        producer: Producer<RingSample>,
        output_rate: u32,
        output_channels: u16,
        generation: u32,
        position: Duration,
    },
    Stop,
}

enum DecoderEvent {
    Probed(AudioInfo),
    Failed(AudioError),
    ThresholdReached { generation: u32 },
    Seeked { generation: u32, position: Duration },
    EndOfStream,
    Drained { generation: u32 },
}

/// Playback pipeline entry point.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioPipeline;

impl AudioPipeline {
    /// Starts playback of `media` through `backend`, reporting events on `events`.
    ///
    /// The call blocks only until the stream is probed and the output stream is
    /// opened. `media` reads must be synchronous; wrap an async domain
    /// `AudioSource` with [`MediaSource::from_audio_source`] on the decoder side.
    pub fn start(
        media: MediaSource,
        config: PipelineConfig,
        backend: Box<dyn OutputBackend>,
        events: Sender<PipelineEvent>,
    ) -> Result<PipelineHandle, AudioError> {
        let cancel = media.cancel_token().unwrap_or_default();
        let read_cancel = media.read_cancel();
        let volume = clamp_volume(config.initial_volume);
        let shared = Arc::new(Shared::new(volume));
        let (control_tx, control_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let args = RunArgs {
            media,
            config,
            backend,
            events,
            shared: Arc::clone(&shared),
            cancel: cancel.clone(),
            read_cancel,
            control_tx: control_tx.clone(),
            control_rx,
            ready_tx,
        };
        let controller = thread::Builder::new()
            .name("deezly-audio-control".to_owned())
            .spawn(move || run_controller(args))
            .map_err(|error| {
                AudioError::unavailable(format!("cannot start audio controller thread: {error}"))
            })?;
        match ready_rx.recv() {
            Ok(Ok(info)) => Ok(PipelineHandle {
                info,
                shared,
                control: control_tx,
                cancel,
                controller: Some(controller),
            }),
            Ok(Err(error)) => {
                let _ = controller.join();
                Err(error)
            }
            Err(_) => {
                let _ = controller.join();
                Err(AudioError::unavailable(
                    "audio controller stopped during startup",
                ))
            }
        }
    }
}

/// Handle controlling a running pipeline and reading its sample-clock position.
pub struct PipelineHandle {
    info: AudioInfo,
    shared: Arc<Shared>,
    control: Sender<Control>,
    cancel: CancellationToken,
    controller: Option<JoinHandle<()>>,
}

impl PipelineHandle {
    /// Format information of the probed stream.
    #[must_use]
    pub const fn info(&self) -> &AudioInfo {
        &self.info
    }

    /// Current playback position from the sample clock (includes the seek base).
    #[must_use]
    pub fn position(&self) -> Duration {
        Duration::from_millis(self.shared.position_ms())
    }

    /// Pauses playback without blocking; the output fades to silence then stops pulling.
    pub fn pause(&self) -> Result<(), AudioError> {
        self.send(PipelineCommand::Pause)
    }

    /// Resumes playback after [`pause`](Self::pause).
    pub fn resume(&self) -> Result<(), AudioError> {
        self.send(PipelineCommand::Resume)
    }

    /// Seeks to `position` (clamped to the reported duration when known).
    pub fn seek(&self, position: Duration) -> Result<(), AudioError> {
        if !self.info.seekable {
            return Err(AudioError::unsupported("stream is not seekable"));
        }
        self.send(PipelineCommand::Seek(position))
    }

    /// Sets the software gain target in `0.0..=1.0`, changed with a 15 ms ramp.
    pub fn set_volume(&self, volume: f32) -> Result<(), AudioError> {
        let volume = clamp_volume(volume);
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
        Ok(())
    }

    /// Number of buffer underruns or overruns reported by the output backend.
    #[must_use]
    pub fn xruns(&self) -> u64 {
        self.shared.xruns.load(Ordering::Relaxed)
    }

    /// Stops playback, cancels pending reads, and joins the controller thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn send(&self, command: PipelineCommand) -> Result<(), AudioError> {
        self.control
            .send(Control::Command(command))
            .map_err(|_| AudioError::unavailable("audio pipeline is not running"))
    }

    fn shutdown(&mut self) {
        self.cancel.cancel();
        let _ = self.control.send(Control::Command(PipelineCommand::Stop));
        if let Some(controller) = self.controller.take() {
            let _ = controller.join();
        }
    }
}

impl Drop for PipelineHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl std::fmt::Debug for PipelineHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PipelineHandle")
            .field("info", &self.info)
            .field("position", &self.position())
            .finish_non_exhaustive()
    }
}

const fn clamp_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

struct RunArgs {
    media: MediaSource,
    config: PipelineConfig,
    backend: Box<dyn OutputBackend>,
    events: Sender<PipelineEvent>,
    shared: Arc<Shared>,
    cancel: CancellationToken,
    read_cancel: Option<ReadCancel>,
    control_tx: Sender<Control>,
    control_rx: Receiver<Control>,
    ready_tx: SyncSender<Result<AudioInfo, AudioError>>,
}

fn stop_decoder(
    decoder_thread: &mut Option<JoinHandle<()>>,
    decoder_tx: &Sender<DecoderCommand>,
    cancel: &CancellationToken,
) {
    cancel.cancel();
    let _ = decoder_tx.send(DecoderCommand::Stop);
    if let Some(handle) = decoder_thread.as_ref() {
        handle.thread().unpark();
    }
    if let Some(handle) = decoder_thread.take() {
        let _ = handle.join();
    }
}

fn run_controller(args: RunArgs) {
    let RunArgs {
        media,
        config,
        mut backend,
        events,
        shared,
        cancel,
        read_cancel,
        control_tx,
        control_rx,
        ready_tx,
    } = args;

    let (backend_tx, backend_rx) = mpsc::channel::<OutputEvent>();
    if let Err(error) = spawn_output_forwarder(&control_tx, backend_rx) {
        let _ = ready_tx.send(Err(error));
        return;
    }

    let (decoder_tx, decoder_rx) = mpsc::channel::<DecoderCommand>();
    let mut decoder_thread =
        match spawn_decoder_thread(media, &shared, &cancel, control_tx, decoder_rx) {
            Ok(handle) => Some(handle),
            Err(error) => {
                let _ = ready_tx.send(Err(error));
                return;
            }
        };

    let info = match await_probe(&control_rx, &mut decoder_thread, &decoder_tx, &cancel) {
        Ok(info) => info,
        Err(error) => {
            let _ = ready_tx.send(Err(error));
            return;
        }
    };

    let setup = match setup_output(
        backend.as_mut(),
        &info,
        config,
        &shared,
        decoder_thread.as_ref(),
        &backend_tx,
    ) {
        Ok(setup) => setup,
        Err(error) => {
            stop_decoder(&mut decoder_thread, &decoder_tx, &cancel);
            let _ = ready_tx.send(Err(error));
            return;
        }
    };

    if cancel.is_cancelled() {
        stop_decoder(&mut decoder_thread, &decoder_tx, &cancel);
        let _ = ready_tx.send(Err(AudioError::unavailable("audio startup cancelled")));
        return;
    }

    let setup_command = DecoderCommand::Setup {
        producer: setup.producer,
        output_rate: setup.output_config.sample_rate,
        output_channels: setup.output_config.channels,
        threshold_samples: setup.threshold_samples,
        generation: 1,
    };
    if decoder_tx.send(setup_command).is_err() {
        stop_decoder(&mut decoder_thread, &decoder_tx, &cancel);
        let _ = ready_tx.send(Err(AudioError::unavailable(
            "decoder stopped during startup",
        )));
        return;
    }

    let mut controller = Controller {
        backend,
        info: info.clone(),
        events,
        shared,
        cancel,
        read_cancel,
        ramp_duration: config.ramp_duration,
        control_rx,
        decoder_tx,
        decoder_thread,
        backend_tx: Some(backend_tx),
        stream: Some(setup.stream),
        state: PipelineState::Playing,
        user_paused: false,
        device_suspended: false,
        generation: 1,
        first_sound_emitted: false,
        threshold_reached: false,
        finished: false,
    };
    let _ = ready_tx.send(Ok(info));
    controller.event_loop();
    controller.cleanup();
}

fn spawn_output_forwarder(
    control_tx: &Sender<Control>,
    backend_rx: Receiver<OutputEvent>,
) -> Result<(), AudioError> {
    let forward_control = control_tx.clone();
    let forwarder = thread::Builder::new()
        .name("deezly-audio-output-events".to_owned())
        .spawn(move || {
            for event in backend_rx {
                if forward_control.send(Control::Output(event)).is_err() {
                    break;
                }
            }
        })
        .map_err(|error| {
            AudioError::unavailable(format!("cannot start output event thread: {error}"))
        })?;
    drop(forwarder);
    Ok(())
}

fn spawn_decoder_thread(
    media: MediaSource,
    shared: &Arc<Shared>,
    cancel: &CancellationToken,
    control_tx: Sender<Control>,
    decoder_rx: Receiver<DecoderCommand>,
) -> Result<JoinHandle<()>, AudioError> {
    let decoder_shared = Arc::clone(shared);
    let decoder_cancel = cancel.clone();
    let panic_control = control_tx.clone();
    thread::Builder::new()
        .name("deezly-audio-decoder".to_owned())
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_decoder(
                    media,
                    decoder_shared,
                    &decoder_cancel,
                    decoder_rx,
                    &control_tx,
                );
            }));
            if outcome.is_err() {
                let _ = panic_control.send(Control::Decoder(DecoderEvent::Failed(
                    AudioError::unavailable("decoder stopped unexpectedly"),
                )));
            }
        })
        .map_err(|error| AudioError::unavailable(format!("cannot start decoder thread: {error}")))
}

fn await_probe(
    control_rx: &Receiver<Control>,
    decoder_thread: &mut Option<JoinHandle<()>>,
    decoder_tx: &Sender<DecoderCommand>,
    cancel: &CancellationToken,
) -> Result<AudioInfo, AudioError> {
    loop {
        match control_rx.recv() {
            Ok(Control::Decoder(DecoderEvent::Probed(info))) => return Ok(info),
            Ok(Control::Decoder(DecoderEvent::Failed(error))) => {
                stop_decoder(decoder_thread, decoder_tx, cancel);
                return Err(error);
            }
            Ok(_) => {}
            Err(_) => {
                stop_decoder(decoder_thread, decoder_tx, cancel);
                return Err(AudioError::unavailable(
                    "audio decoder stopped before probing",
                ));
            }
        }
    }
}

struct OutputSetup {
    output_config: OutputConfig,
    stream: Box<dyn OutputStream>,
    producer: Producer<RingSample>,
    threshold_samples: usize,
}

struct OpenedOutput {
    output_config: OutputConfig,
    stream: Box<dyn OutputStream>,
    producer: Producer<RingSample>,
    capacity: usize,
}

fn open_output(
    backend: &mut dyn OutputBackend,
    info: &AudioInfo,
    shared: &Arc<Shared>,
    decoder_thread: Option<Thread>,
    ramp_duration: Duration,
    backend_tx: &Sender<OutputEvent>,
) -> Result<OpenedOutput, AudioError> {
    let request = OutputRequest {
        source_rate: info.sample_rate,
        source_channels: info.channels,
    };
    let output_config = backend.select_config(&request)?;
    if output_config.sample_rate == 0 || output_config.channels == 0 {
        return Err(AudioError::unavailable("invalid output configuration"));
    }
    let _ = ChannelLayout::new(info.channels, output_config.channels)?;
    let capacity = ring::ring_capacity_samples(output_config.sample_rate, output_config.channels);
    if capacity < usize::from(output_config.channels) {
        return Err(AudioError::unavailable("invalid output configuration"));
    }
    let (producer, consumer) = ring::create_ring(capacity);
    shared
        .output_rate
        .store(output_config.sample_rate, Ordering::Release);
    let mut renderer = Renderer::new(
        consumer,
        Arc::clone(shared),
        output_config.channels,
        decoder_thread,
        ramp_duration,
    );
    let render: RenderCallback = Box::new(move |data: &mut [f32]| renderer.render(data));
    let stream = backend.open_stream(&output_config, render, backend_tx.clone())?;
    Ok(OpenedOutput {
        output_config,
        stream,
        producer,
        capacity,
    })
}

fn setup_output(
    backend: &mut dyn OutputBackend,
    info: &AudioInfo,
    config: PipelineConfig,
    shared: &Arc<Shared>,
    decoder_thread: Option<&JoinHandle<()>>,
    backend_tx: &Sender<OutputEvent>,
) -> Result<OutputSetup, AudioError> {
    let opened = open_output(
        backend,
        info,
        shared,
        decoder_thread.map(|handle| handle.thread().clone()),
        config.ramp_duration,
        backend_tx,
    )?;
    shared.played_frames.store(0, Ordering::Release);
    shared.played_generation.store(0, Ordering::Release);
    shared.base_ms.store(0, Ordering::Release);
    shared.active_generation.store(1, Ordering::Release);
    shared.gate_generation.store(0, Ordering::Release);
    let threshold = ring::threshold_samples(
        config.start_threshold,
        opened.output_config.sample_rate,
        opened.output_config.channels,
    )
    .min(opened.capacity);
    Ok(OutputSetup {
        output_config: opened.output_config,
        stream: opened.stream,
        producer: opened.producer,
        threshold_samples: threshold,
    })
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "the controller tracks independent playback, device, startup and completion flags"
)]
struct Controller {
    backend: Box<dyn OutputBackend>,
    info: AudioInfo,
    events: Sender<PipelineEvent>,
    shared: Arc<Shared>,
    cancel: CancellationToken,
    read_cancel: Option<ReadCancel>,
    ramp_duration: Duration,
    control_rx: Receiver<Control>,
    decoder_tx: Sender<DecoderCommand>,
    decoder_thread: Option<JoinHandle<()>>,
    backend_tx: Option<Sender<OutputEvent>>,
    stream: Option<Box<dyn OutputStream>>,
    state: PipelineState,
    user_paused: bool,
    device_suspended: bool,
    generation: u32,
    first_sound_emitted: bool,
    threshold_reached: bool,
    finished: bool,
}

impl Controller {
    fn event_loop(&mut self) {
        while !self.finished {
            match self.control_rx.recv() {
                Ok(Control::Decoder(event)) => self.on_decoder_event(event),
                Ok(Control::Output(event)) => self.on_output_event(event),
                Ok(Control::Command(command)) => self.on_command(command),
                Err(_) => self.finished = true,
            }
        }
    }

    fn cleanup(&mut self) {
        self.cancel.cancel();
        let _ = self.decoder_tx.send(DecoderCommand::Stop);
        if let Some(handle) = self.decoder_thread.as_ref() {
            handle.thread().unpark();
        }
        self.stream = None;
        drop(self.backend_tx.take());
        if let Some(handle) = self.decoder_thread.take() {
            let _ = handle.join();
        }
    }

    fn send_event(&self, event: PipelineEvent) {
        let _ = self.events.send(event);
    }

    fn set_state(&mut self, state: PipelineState) {
        if self.state != state {
            self.state = state;
            self.send_event(PipelineEvent::StateChanged(state));
        }
    }

    fn gate_is_open(&self) -> bool {
        self.shared.gate_generation.load(Ordering::Acquire)
            == self.shared.active_generation.load(Ordering::Acquire)
    }

    fn emit_first_sound_if_ready(&mut self) {
        if !self.first_sound_emitted
            && self.threshold_reached
            && self.state == PipelineState::Playing
            && self.gate_is_open()
        {
            self.first_sound_emitted = true;
            self.send_event(PipelineEvent::FirstSound);
        }
    }

    fn position(&self) -> Duration {
        Duration::from_millis(self.shared.position_ms())
    }

    fn on_decoder_event(&mut self, event: DecoderEvent) {
        match event {
            DecoderEvent::Probed(_) | DecoderEvent::EndOfStream => {}
            DecoderEvent::Failed(error) => {
                if !self.cancel.is_cancelled() {
                    self.send_event(PipelineEvent::Error(error));
                }
                self.finished = true;
            }
            DecoderEvent::ThresholdReached { generation } => {
                if generation == self.generation {
                    self.threshold_reached = true;
                    self.shared
                        .gate_generation
                        .store(generation, Ordering::Release);
                    self.emit_first_sound_if_ready();
                }
            }
            DecoderEvent::Seeked {
                generation,
                position,
            } => {
                if generation == self.generation {
                    self.send_event(PipelineEvent::Seeked { position });
                }
            }
            DecoderEvent::Drained { generation } => {
                if generation == self.generation {
                    self.send_event(PipelineEvent::TrackEnded);
                    self.finished = true;
                }
            }
        }
    }

    fn on_command(&mut self, command: PipelineCommand) {
        match command {
            PipelineCommand::Stop => self.finished = true,
            PipelineCommand::Pause => {
                self.user_paused = true;
                self.shared.paused.store(true, Ordering::Release);
                let state = if self.device_suspended {
                    PipelineState::DeviceUnavailable
                } else {
                    PipelineState::Paused
                };
                self.set_state(state);
            }
            PipelineCommand::Resume => {
                self.user_paused = false;
                self.shared
                    .paused
                    .store(self.device_suspended, Ordering::Release);
                let state = if self.device_suspended {
                    PipelineState::DeviceUnavailable
                } else {
                    PipelineState::Playing
                };
                self.set_state(state);
                self.emit_first_sound_if_ready();
            }
            PipelineCommand::Seek(target) => self.seek(target),
        }
    }

    fn seek(&mut self, target: Duration) {
        let clamped = self
            .info
            .duration
            .map_or(target, |duration| target.min(duration));
        let generation = next_generation(self.generation);
        self.generation = generation;
        let millis = u64::try_from(clamped.as_millis()).unwrap_or(u64::MAX);
        self.shared.played_frames.store(0, Ordering::Release);
        self.shared.played_generation.store(0, Ordering::Release);
        self.shared.base_ms.store(millis, Ordering::Release);
        self.shared
            .active_generation
            .store(generation, Ordering::Release);
        self.shared
            .gate_generation
            .store(generation, Ordering::Release);
        if self
            .decoder_tx
            .send(DecoderCommand::Seek {
                target: clamped,
                generation,
            })
            .is_err()
        {
            self.send_event(PipelineEvent::Error(AudioError::unavailable(
                "audio decoder is not running",
            )));
            self.finished = true;
        } else {
            if let Some(read_cancel) = &self.read_cancel {
                read_cancel.cancel_pending();
            }
            if let Some(handle) = self.decoder_thread.as_ref() {
                handle.thread().unpark();
            }
        }
    }

    fn on_output_event(&mut self, event: OutputEvent) {
        match event {
            OutputEvent::Xrun => {
                self.shared.xruns.fetch_add(1, Ordering::Relaxed);
            }
            OutputEvent::DeviceChanged => {
                if self.device_suspended {
                    match self.rebuild_stream() {
                        Ok(()) => {
                            self.device_suspended = false;
                            self.threshold_reached = true;
                            self.shared
                                .paused
                                .store(self.user_paused, Ordering::Release);
                            let state = if self.user_paused {
                                PipelineState::Paused
                            } else {
                                PipelineState::Playing
                            };
                            self.set_state(state);
                            self.emit_first_sound_if_ready();
                        }
                        Err(error) => {
                            self.send_event(PipelineEvent::Error(error));
                            self.finished = true;
                        }
                    }
                }
            }
            OutputEvent::DeviceNotAvailable => {
                if !self.device_suspended {
                    self.device_suspended = true;
                    self.shared.paused.store(true, Ordering::Release);
                    self.set_state(PipelineState::DeviceUnavailable);
                }
            }
            OutputEvent::StreamInvalidated => match self.rebuild_stream() {
                Ok(()) => {
                    let was_suspended = self.device_suspended;
                    self.device_suspended = false;
                    self.threshold_reached = true;
                    self.shared
                        .paused
                        .store(self.user_paused, Ordering::Release);
                    let state = if self.user_paused {
                        PipelineState::Paused
                    } else {
                        PipelineState::Playing
                    };
                    if was_suspended {
                        self.set_state(state);
                    }
                    self.emit_first_sound_if_ready();
                }
                Err(error) => {
                    self.send_event(PipelineEvent::Error(error));
                    self.finished = true;
                }
            },
            OutputEvent::Fatal(error) => {
                self.send_event(PipelineEvent::Error(error));
                self.finished = true;
            }
        }
    }

    fn rebuild_stream(&mut self) -> Result<(), AudioError> {
        let position = self.position();
        let millis = u64::try_from(position.as_millis()).unwrap_or(u64::MAX);
        let backend_tx = self
            .backend_tx
            .as_ref()
            .ok_or_else(|| AudioError::unavailable("output event channel is closed"))?
            .clone();
        let decoder_handle = self
            .decoder_thread
            .as_ref()
            .map(|handle| handle.thread().clone());
        self.stream = None;
        let opened = open_output(
            self.backend.as_mut(),
            &self.info,
            &self.shared,
            decoder_handle,
            self.ramp_duration,
            &backend_tx,
        )?;
        let generation = next_generation(self.generation);
        self.generation = generation;
        self.shared.played_frames.store(0, Ordering::Release);
        self.shared.played_generation.store(0, Ordering::Release);
        self.shared.base_ms.store(millis, Ordering::Release);
        self.shared
            .active_generation
            .store(generation, Ordering::Release);
        self.shared
            .gate_generation
            .store(generation, Ordering::Release);
        self.stream = Some(opened.stream);
        self.decoder_tx
            .send(DecoderCommand::Reconfigure {
                producer: opened.producer,
                output_rate: opened.output_config.sample_rate,
                output_channels: opened.output_config.channels,
                generation,
                position,
            })
            .map_err(|_| AudioError::unavailable("audio decoder is not running"))?;
        if let Some(read_cancel) = &self.read_cancel {
            read_cancel.cancel_pending();
        }
        if let Some(handle) = self.decoder_thread.as_ref() {
            handle.thread().unpark();
        }
        Ok(())
    }
}

const fn next_generation(current: u32) -> u32 {
    let next = current.wrapping_add(1);
    if next == 0 { 1 } else { next }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelLayout {
    Same,
    MonoToStereo,
    StereoToMono,
}

impl ChannelLayout {
    fn new(source: u16, output: u16) -> Result<Self, AudioError> {
        if source == output && source > 0 {
            Ok(Self::Same)
        } else if source == 1 && output == 2 {
            Ok(Self::MonoToStereo)
        } else if source == 2 && output == 1 {
            Ok(Self::StereoToMono)
        } else {
            Err(AudioError::unavailable(format!(
                "no supported channel mapping from {source} to {output} channels"
            )))
        }
    }

    fn map(self, samples: Vec<f32>) -> Vec<f32> {
        match self {
            Self::Same => samples,
            Self::MonoToStereo => {
                let mut output = Vec::with_capacity(samples.len().saturating_mul(2));
                for sample in samples {
                    output.push(sample);
                    output.push(sample);
                }
                output
            }
            Self::StereoToMono => {
                let mut output = Vec::with_capacity(samples.len() / 2);
                for [left, right] in samples.as_chunks::<2>().0 {
                    output.push(f32::midpoint(*left, *right));
                }
                output
            }
        }
    }
}

/// Render callback state: pops tagged ring frames, applies gain, fills silence on underrun.
struct Renderer {
    consumer: Consumer<RingSample>,
    shared: Arc<Shared>,
    channels: usize,
    ramp: GainRamp,
    local_generation: u32,
    local_played_frames: u64,
    decoder_thread: Option<Thread>,
}

impl Renderer {
    fn new(
        consumer: Consumer<RingSample>,
        shared: Arc<Shared>,
        channels: u16,
        decoder_thread: Option<Thread>,
        ramp_duration: Duration,
    ) -> Self {
        let rate = shared.output_rate.load(Ordering::Acquire).max(1);
        let ramp = GainRamp::new(rate, ramp_duration);
        Self {
            consumer,
            shared,
            channels: usize::from(channels),
            ramp,
            local_generation: 0,
            local_played_frames: 0,
            decoder_thread,
        }
    }

    fn render(&mut self, data: &mut [f32]) {
        let channels = self.channels;
        if channels == 0 {
            data.fill(0.0);
            return;
        }
        let active = self.shared.active_generation.load(Ordering::Acquire);
        let paused = self.shared.paused.load(Ordering::Acquire);
        let target_gain = if paused {
            0.0
        } else {
            self.shared.target_volume()
        };
        self.ramp.set_target(target_gain);
        if active != self.local_generation {
            self.local_generation = active;
            self.local_played_frames = 0;
            self.ramp.reset_and_ramp();
        }
        let gate_open = self.shared.gate_generation.load(Ordering::Acquire) == active;
        let mut popped_any = false;
        data.fill(0.0);
        if !gate_open || (paused && self.ramp.is_silent()) {
            if !gate_open {
                self.ramp.reset_and_ramp();
            }
        } else {
            let frames_total = data.len() / channels;
            let mut frame_index = 0usize;
            while frame_index < frames_total {
                if paused && self.ramp.is_silent() {
                    break;
                }
                if self.drop_stale_frames(active) {
                    popped_any = true;
                }
                if self.consumer.slots() < channels {
                    self.ramp.reset_and_ramp();
                    break;
                }
                let start = frame_index * channels;
                let Some(frame) = data.get_mut(start..start + channels) else {
                    break;
                };
                let mut stale = false;
                let mut failed = false;
                for (channel, slot) in frame.iter_mut().enumerate() {
                    if let Ok(sample) = self.consumer.pop() {
                        popped_any = true;
                        if sample.generation != active {
                            stale = true;
                        } else if channel < channels {
                            *slot = sample.value;
                        }
                    } else {
                        failed = true;
                        break;
                    }
                }
                if failed {
                    frame.fill(0.0);
                    self.ramp.reset_and_ramp();
                    break;
                }
                if stale {
                    frame.fill(0.0);
                    continue;
                }
                let gain = self.ramp.next_gain();
                for sample in frame.iter_mut() {
                    *sample *= gain;
                }
                self.local_played_frames = self.local_played_frames.saturating_add(1);
                frame_index += 1;
            }
        }
        self.shared
            .played_frames
            .store(self.local_played_frames, Ordering::Release);
        self.shared
            .played_generation
            .store(active, Ordering::Release);
        if popped_any && let Some(thread) = &self.decoder_thread {
            thread.unpark();
        }
    }

    /// Drops complete stale-generation frames at the head of the ring without
    /// consuming output time, so a seek does not play ring silence first.
    fn drop_stale_frames(&mut self, active: u32) -> bool {
        let channels = self.channels;
        let mut dropped_any = false;
        loop {
            let head_is_active = self
                .consumer
                .peek()
                .is_ok_and(|sample| sample.generation == active);
            if head_is_active || self.consumer.slots() < channels {
                break;
            }
            let mut dropped = 0usize;
            for _ in 0..channels {
                if self.consumer.pop().is_ok() {
                    dropped += 1;
                    dropped_any = true;
                } else {
                    break;
                }
            }
            if dropped == 0 {
                break;
            }
        }
        dropped_any
    }
}

fn run_decoder(
    media: MediaSource,
    shared: Arc<Shared>,
    cancel: &CancellationToken,
    command_rx: Receiver<DecoderCommand>,
    control: &Sender<Control>,
) {
    let probed = match decode::open(media) {
        Ok(probed) => probed,
        Err(error) => {
            let _ = control.send(Control::Decoder(DecoderEvent::Failed(error)));
            return;
        }
    };
    if cancel.is_cancelled() {
        let _ = control.send(Control::Decoder(DecoderEvent::Failed(
            AudioError::unavailable("audio startup cancelled"),
        )));
        return;
    }
    let info = probed.info.clone();
    if control
        .send(Control::Decoder(DecoderEvent::Probed(info)))
        .is_err()
    {
        return;
    }
    let setup = loop {
        match command_rx.recv() {
            Ok(DecoderCommand::Setup {
                producer,
                output_rate,
                output_channels,
                threshold_samples,
                generation,
            }) => {
                break SetupArgs {
                    producer,
                    output_rate,
                    output_channels,
                    threshold_samples,
                    generation,
                };
            }
            Ok(DecoderCommand::Stop) | Err(_) => return,
            Ok(_) => {}
        }
    };
    if cancel.is_cancelled() {
        return;
    }
    let mut runtime = match DecoderRuntime::new(
        probed,
        shared,
        cancel.clone(),
        control.clone(),
        command_rx,
        setup,
    ) {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = control.send(Control::Decoder(DecoderEvent::Failed(error)));
            return;
        }
    };
    if let Err(error) = runtime.run()
        && !runtime.cancel.is_cancelled()
    {
        let _ = runtime
            .control
            .send(Control::Decoder(DecoderEvent::Failed(error)));
    }
}

struct SetupArgs {
    producer: Producer<RingSample>,
    output_rate: u32,
    output_channels: u16,
    threshold_samples: usize,
    generation: u32,
}

enum PollOutcome {
    None,
    Restart,
    Stop,
}

enum PushOutcome {
    Complete,
    Restart,
    Exit,
}

enum Step {
    Continue,
    Restart,
    Exit,
    EndOfStream,
}

struct DecoderRuntime {
    probed: decode::Probed,
    source_rate: u32,
    source_channels: u16,
    shared: Arc<Shared>,
    cancel: CancellationToken,
    control: Sender<Control>,
    command_rx: Receiver<DecoderCommand>,
    producer: Producer<RingSample>,
    output_channels: u16,
    layout: ChannelLayout,
    resampler: Option<StreamResampler>,
    generation: u32,
    pushed_samples: u64,
    threshold_samples: usize,
    threshold_reported: bool,
    waiting_drain: bool,
}

impl DecoderRuntime {
    fn new(
        probed: decode::Probed,
        shared: Arc<Shared>,
        cancel: CancellationToken,
        control: Sender<Control>,
        command_rx: Receiver<DecoderCommand>,
        setup: SetupArgs,
    ) -> Result<Self, AudioError> {
        let source_rate = probed.info.sample_rate;
        let source_channels = probed.info.channels;
        let layout = ChannelLayout::new(source_channels, setup.output_channels)?;
        let resampler = build_resampler(source_rate, setup.output_rate, source_channels)?;
        Ok(Self {
            probed,
            source_rate,
            source_channels,
            shared,
            cancel,
            control,
            command_rx,
            producer: setup.producer,
            output_channels: setup.output_channels,
            layout,
            resampler,
            generation: setup.generation,
            pushed_samples: 0,
            threshold_samples: setup.threshold_samples,
            threshold_reported: false,
            waiting_drain: false,
        })
    }

    fn run(&mut self) -> Result<(), AudioError> {
        loop {
            if self.cancel.is_cancelled() {
                return Ok(());
            }
            match self.poll_commands()? {
                PollOutcome::Stop => return Ok(()),
                PollOutcome::Restart | PollOutcome::None => {}
            }
            if self.waiting_drain {
                if self.drain_complete() {
                    let _ = self.control.send(Control::Decoder(DecoderEvent::Drained {
                        generation: self.generation,
                    }));
                    return Ok(());
                }
                thread::park();
                continue;
            }
            match self.decode_and_push() {
                Ok(step) => match step {
                    Step::Continue | Step::Restart => {}
                    Step::Exit => return Ok(()),
                    Step::EndOfStream => {
                        let _ = self
                            .control
                            .send(Control::Decoder(DecoderEvent::EndOfStream));
                        self.waiting_drain = true;
                    }
                },
                Err(error) => {
                    // A seek or stream rebuild cancels the in-flight source
                    // read; apply the pending command instead of failing.
                    if self.cancel.is_cancelled() {
                        return Ok(());
                    }
                    match self.poll_commands()? {
                        PollOutcome::None => return Err(error),
                        PollOutcome::Restart => {}
                        PollOutcome::Stop => return Ok(()),
                    }
                }
            }
        }
    }

    fn drain_complete(&self) -> bool {
        if self.pushed_samples == 0 {
            return true;
        }
        let active = self.shared.active_generation.load(Ordering::Acquire);
        if active != self.generation {
            return false;
        }
        let played_generation = self.shared.played_generation.load(Ordering::Acquire);
        let played_frames = self.shared.played_frames.load(Ordering::Acquire);
        let channels = u64::from(self.output_channels.max(1));
        let pushed_frames = self.pushed_samples / channels;
        played_generation == self.generation && played_frames >= pushed_frames
    }

    fn poll_commands(&mut self) -> Result<PollOutcome, AudioError> {
        loop {
            match self.command_rx.try_recv() {
                Ok(command) => match self.apply_command(command)? {
                    CommandApply::Continue => {}
                    CommandApply::Restart => return Ok(PollOutcome::Restart),
                    CommandApply::Stop => return Ok(PollOutcome::Stop),
                },
                Err(TryRecvError::Empty) => return Ok(PollOutcome::None),
                Err(TryRecvError::Disconnected) => return Ok(PollOutcome::Stop),
            }
        }
    }

    fn apply_command(&mut self, command: DecoderCommand) -> Result<CommandApply, AudioError> {
        match command {
            DecoderCommand::Setup { .. } => Ok(CommandApply::Continue),
            DecoderCommand::Stop => Ok(CommandApply::Stop),
            DecoderCommand::Seek { target, generation } => {
                self.seek_to(target)?;
                self.generation = generation;
                self.pushed_samples = 0;
                self.waiting_drain = false;
                self.threshold_reported = true;
                let _ = self.control.send(Control::Decoder(DecoderEvent::Seeked {
                    generation,
                    position: target,
                }));
                Ok(CommandApply::Restart)
            }
            DecoderCommand::Reconfigure {
                producer,
                output_rate,
                output_channels,
                generation,
                position,
            } => {
                self.producer = producer;
                self.output_channels = output_channels;
                self.layout = ChannelLayout::new(self.source_channels, output_channels)?;
                self.resampler =
                    build_resampler(self.source_rate, output_rate, self.source_channels)?;
                self.seek_to(position)?;
                self.generation = generation;
                self.pushed_samples = 0;
                self.waiting_drain = false;
                self.threshold_reported = true;
                Ok(CommandApply::Restart)
            }
        }
    }

    fn seek_to(&mut self, target: Duration) -> Result<(), AudioError> {
        self.probed.seek(target)?;
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
        Ok(())
    }

    fn decode_and_push(&mut self) -> Result<Step, AudioError> {
        let Some(chunk) = self.probed.next_chunk()? else {
            let flushed = match &mut self.resampler {
                Some(resampler) => resampler.flush()?,
                None => Vec::new(),
            };
            if !flushed.is_empty() {
                let output = self.layout.map(flushed);
                match self.push_samples(&output)? {
                    PushOutcome::Complete => {}
                    PushOutcome::Restart => return Ok(Step::Restart),
                    PushOutcome::Exit => return Ok(Step::Exit),
                }
            }
            self.report_threshold_if_needed(true);
            return Ok(Step::EndOfStream);
        };
        let pcm = match &mut self.resampler {
            Some(resampler) => resampler.push(&chunk.samples)?,
            None => chunk.samples,
        };
        if pcm.is_empty() {
            return Ok(Step::Continue);
        }
        let output = self.layout.map(pcm);
        match self.push_samples(&output)? {
            PushOutcome::Complete => Ok(Step::Continue),
            PushOutcome::Restart => Ok(Step::Restart),
            PushOutcome::Exit => Ok(Step::Exit),
        }
    }

    fn report_threshold_if_needed(&mut self, end_of_stream: bool) {
        if !self.threshold_reported
            && (end_of_stream
                || self.pushed_samples >= u64::try_from(self.threshold_samples).unwrap_or(u64::MAX))
        {
            self.threshold_reported = true;
            let _ = self
                .control
                .send(Control::Decoder(DecoderEvent::ThresholdReached {
                    generation: self.generation,
                }));
        }
    }

    fn push_samples(&mut self, samples: &[f32]) -> Result<PushOutcome, AudioError> {
        let channels = usize::from(self.output_channels);
        if channels == 0 || !samples.len().is_multiple_of(channels) {
            return Err(AudioError::invalid_content(
                "interleaved output is not frame aligned",
            ));
        }
        let generation = self.generation;
        for frame in samples.chunks_exact(channels) {
            loop {
                if self.cancel.is_cancelled() {
                    return Ok(PushOutcome::Exit);
                }
                if self.producer.slots() >= channels {
                    for value in frame {
                        let sample = RingSample {
                            value: *value,
                            generation,
                        };
                        if self.producer.push(sample).is_err() {
                            return Err(AudioError::unavailable("audio ring rejected a sample"));
                        }
                        self.pushed_samples = self.pushed_samples.saturating_add(1);
                    }
                    break;
                }
                match self.poll_commands()? {
                    PollOutcome::None => {}
                    PollOutcome::Restart => return Ok(PushOutcome::Restart),
                    PollOutcome::Stop => return Ok(PushOutcome::Exit),
                }
                if self.cancel.is_cancelled() {
                    return Ok(PushOutcome::Exit);
                }
                if self.producer.slots() < channels {
                    thread::park();
                }
            }
            self.report_threshold_if_needed(false);
        }
        Ok(PushOutcome::Complete)
    }
}

enum CommandApply {
    Continue,
    Restart,
    Stop,
}

fn build_resampler(
    source_rate: u32,
    output_rate: u32,
    channels: u16,
) -> Result<Option<StreamResampler>, AudioError> {
    if source_rate == output_rate {
        Ok(None)
    } else {
        StreamResampler::new(source_rate, output_rate, channels).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_renderer(channels: u16, rate: u32) -> (Arc<Shared>, Producer<RingSample>, Renderer) {
        let shared = Arc::new(Shared::new(1.0));
        shared.output_rate.store(rate, Ordering::Release);
        shared.active_generation.store(1, Ordering::Release);
        let capacity = ring::ring_capacity_samples(rate, channels);
        let (producer, consumer) = ring::create_ring(capacity);
        let renderer = Renderer::new(
            consumer,
            Arc::clone(&shared),
            channels,
            None,
            Duration::from_millis(DEFAULT_RAMP_MS),
        );
        (shared, producer, renderer)
    }

    fn push_frames(
        producer: &mut Producer<RingSample>,
        channels: usize,
        frames: usize,
        generation: u32,
        value: f32,
    ) {
        for _ in 0..frames {
            for _ in 0..channels {
                producer
                    .push(RingSample { value, generation })
                    .expect("ring has capacity");
            }
        }
    }

    #[test]
    fn renderer_gate_blocks_output_until_threshold_generation_opens() {
        let (shared, mut producer, mut renderer) = test_renderer(2, 44_100);
        push_frames(&mut producer, 2, 100, 1, 0.5);
        let mut buffer = vec![0.0f32; 200];
        renderer.render(&mut buffer);
        assert!(buffer.iter().all(|value| value.abs() < f32::EPSILON));
        assert_eq!(shared.played_frames.load(Ordering::Acquire), 0);

        shared.gate_generation.store(1, Ordering::Release);
        renderer.render(&mut buffer);
        assert!(buffer.iter().any(|value| value.abs() > 0.001));
        assert_eq!(shared.played_frames.load(Ordering::Acquire), 100);
        assert_eq!(shared.played_generation.load(Ordering::Acquire), 1);
    }

    #[test]
    fn renderer_ramps_gain_and_pauses_to_silence_then_resumes() {
        let (shared, mut producer, mut renderer) = test_renderer(1, 44_100);
        shared.gate_generation.store(1, Ordering::Release);
        push_frames(&mut producer, 1, 5_000, 1, 0.8);

        let mut first = vec![0.0f32; 100];
        renderer.render(&mut first);
        assert!(first[0] > 0.0 && first[0] < 0.01);
        assert!(first[99] > first[0]);
        let mut second = vec![0.0f32; 800];
        renderer.render(&mut second);
        let steady = second[700];
        assert!((steady - 0.8).abs() < 0.01, "steady={steady}");

        renderer
            .shared
            .volume
            .store(0.25f32.to_bits(), Ordering::Relaxed);
        let mut changed = vec![0.0f32; 800];
        renderer.render(&mut changed);
        let mut max_jump = 0.0f32;
        let mut previous = steady;
        for value in &changed {
            max_jump = max_jump.max((value - previous).abs());
            previous = *value;
        }
        assert!(max_jump <= 0.55 / 662.0 + 1e-3, "max_jump={max_jump}");
        assert!(previous > 0.0);

        let played_before_pause = shared.played_frames.load(Ordering::Acquire);
        shared.paused.store(true, Ordering::Release);
        let mut fade = vec![0.0f32; 1_000];
        renderer.render(&mut fade);
        assert!(fade.iter().all(|value| value.abs() < 0.3));
        let mut silent = vec![0.0f32; 256];
        renderer.render(&mut silent);
        assert!(silent.iter().all(|value| value.abs() < f32::EPSILON));
        let played_after_pause = shared.played_frames.load(Ordering::Acquire);
        renderer.render(&mut silent);
        assert_eq!(
            shared.played_frames.load(Ordering::Acquire),
            played_after_pause
        );
        assert!(played_after_pause >= played_before_pause);

        shared.paused.store(false, Ordering::Release);
        let mut resumed = vec![0.0f32; 400];
        renderer.render(&mut resumed);
        assert!(resumed[0] > 0.0 && resumed[0] < 0.01);
        assert!(resumed.iter().any(|value| value.abs() > 0.001));
    }

    #[test]
    fn renderer_drops_stale_generation_frames_without_spending_output_time() {
        let (shared, mut producer, mut renderer) = test_renderer(2, 48_000);
        push_frames(&mut producer, 2, 10, 1, 0.7);
        push_frames(&mut producer, 2, 10, 2, 0.4);
        shared.active_generation.store(2, Ordering::Release);
        shared.gate_generation.store(2, Ordering::Release);
        renderer.local_generation = 2;
        renderer.ramp.set_target(1.0);
        renderer.ramp.snap_to_target();
        let mut buffer = vec![0.0f32; 40 * 2];
        renderer.render(&mut buffer);
        assert_eq!(shared.played_frames.load(Ordering::Acquire), 10);
        assert_eq!(shared.played_generation.load(Ordering::Acquire), 2);
        let head = &buffer[..10 * 2];
        let peak = head.iter().fold(0.0f32, |acc, value| acc.max(value.abs()));
        assert!(peak > 0.2 && peak <= 0.4 + 1e-3, "peak={peak}");
        let tail = &buffer[10 * 2..];
        assert!(
            tail.iter().all(|value| value.abs() < f32::EPSILON),
            "stale frames are discarded instead of becoming silent output frames"
        );
    }

    #[test]
    fn renderer_uses_configured_ramp_duration() {
        let shared = Arc::new(Shared::new(1.0));
        shared.output_rate.store(44_100, Ordering::Release);
        shared.gate_generation.store(1, Ordering::Release);
        let capacity = ring::ring_capacity_samples(44_100, 1);
        let (mut producer, consumer) = ring::create_ring(capacity);
        let mut renderer = Renderer::new(
            consumer,
            Arc::clone(&shared),
            1,
            None,
            Duration::from_millis(100),
        );
        push_frames(&mut producer, 1, 5_000, 1, 1.0);
        let mut buffer = vec![0.0f32; 4_410];
        renderer.render(&mut buffer);
        let midpoint = buffer[882];
        assert!(
            midpoint > 0.15 && midpoint < 0.25,
            "100 ms ramp midpoint={midpoint}"
        );
        assert!(buffer[4_409] > 0.99, "ramp completes after 100 ms");
    }

    #[test]
    fn renderer_fills_silence_on_underrun_and_reports_sample_clock_position() {
        let (shared, mut producer, mut renderer) = test_renderer(2, 48_000);
        shared.gate_generation.store(1, Ordering::Release);
        shared.base_ms.store(1_000, Ordering::Release);
        let mut empty = vec![0.0f32; 64];
        renderer.render(&mut empty);
        assert!(empty.iter().all(|value| value.abs() < f32::EPSILON));
        assert_eq!(shared.played_frames.load(Ordering::Acquire), 0);

        push_frames(&mut producer, 2, 4_800, 1, 0.5);
        let mut buffer = vec![0.0f32; 4_800 * 2];
        renderer.render(&mut buffer);
        assert_eq!(shared.played_frames.load(Ordering::Acquire), 4_800);
        let position = shared.position_ms();
        assert!((1_095..=1_105).contains(&position), "position={position}");
    }

    #[test]
    fn pipeline_configs_use_local_and_network_thresholds() {
        let local = PipelineConfig::local();
        assert_eq!(local.start_threshold, LOCAL_START_THRESHOLD);
        assert_eq!(local.start_threshold, Duration::from_millis(250));
        let network = PipelineConfig::network();
        assert_eq!(network.start_threshold, NETWORK_START_THRESHOLD);
        assert_eq!(network.start_threshold, Duration::from_secs(1));
        assert_eq!(local.ramp_duration, Duration::from_millis(15));
        assert_eq!(network.ramp_duration, Duration::from_millis(15));
    }

    #[test]
    fn channel_layout_maps_mono_stereo_and_rejects_other_layouts() {
        assert_eq!(ChannelLayout::new(2, 2).expect("same"), ChannelLayout::Same);
        assert_eq!(
            ChannelLayout::new(1, 2).expect("upmix"),
            ChannelLayout::MonoToStereo
        );
        assert_eq!(
            ChannelLayout::new(2, 1).expect("downmix"),
            ChannelLayout::StereoToMono
        );
        assert!(ChannelLayout::new(1, 6).is_err());
        let upmixed = ChannelLayout::MonoToStereo.map(vec![0.5, -0.5]);
        assert_eq!(upmixed, vec![0.5, 0.5, -0.5, -0.5]);
        let downmixed = ChannelLayout::StereoToMono.map(vec![0.5, -0.5, 1.0, 1.0]);
        assert_eq!(downmixed, vec![0.0, 1.0]);
    }

    #[test]
    fn provider_error_kind_is_preserved_for_source_failures() {
        let error = AudioError::source_error_kind(
            deezly_domain::error::ProviderErrorKind::Network,
            "reset",
        );
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Network
        );
    }
}
