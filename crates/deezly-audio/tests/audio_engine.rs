//! End-to-end tests of the audio pipeline through the in-memory output test double.

#![cfg(feature = "testing")]
#![allow(
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests use synthetic fixtures and mock handles in end-to-end scenarios"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use deezly_audio::testing::{MemorySource, TestOutputBackend, TestOutputHandle};
use deezly_audio::{
    AudioError, AudioPipeline, MediaSource, OutputConfig, OutputEvent, PipelineConfig,
    PipelineEvent, PipelineHandle, PipelineState, RangeSource,
};
use deezly_domain::error::{ProviderError, ProviderErrorKind};
use deezly_domain::provider::{AudioReader, AudioSource};
use tokio_util::sync::CancellationToken;

const EVENT_TIMEOUT: Duration = Duration::from_secs(5);

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    std::fs::read(&path).expect("fixture file is readable")
}

fn fixture_media(name: &str) -> MediaSource {
    MediaSource::new(Box::new(MemorySource::new(fixture_bytes(name))))
}

fn recv_event(events: &Receiver<PipelineEvent>) -> PipelineEvent {
    events
        .recv_timeout(EVENT_TIMEOUT)
        .expect("pipeline event within timeout")
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0_f32, |acc, value| acc.max(value.abs()))
}

fn render_audible_within(output: &TestOutputHandle, max_frames: usize) -> Option<Vec<f32>> {
    let mut rendered = 0usize;
    while rendered < max_frames {
        let samples = output.render(512).ok()?;
        rendered += 512;
        if peak(&samples) > 0.01 {
            return Some(samples);
        }
        thread::yield_now();
    }
    None
}

fn render_until_audible(output: &TestOutputHandle) -> Vec<f32> {
    render_audible_within(output, 200 * 512).expect("audible output within 200 render buffers")
}

const fn stereo_config(sample_rate: u32) -> OutputConfig {
    OutputConfig {
        sample_rate,
        channels: 2,
    }
}

#[derive(Debug)]
struct Running {
    playback: PipelineHandle,
    output: TestOutputHandle,
    events: Receiver<PipelineEvent>,
}

fn start_pipeline(
    media: MediaSource,
    config: PipelineConfig,
    backend: TestOutputBackend,
    output: TestOutputHandle,
) -> Running {
    let (events_tx, events_rx) = mpsc::channel();
    let playback =
        AudioPipeline::start(media, config, Box::new(backend), events_tx).expect("pipeline starts");
    Running {
        playback,
        output,
        events: events_rx,
    }
}

/// Builds a PCM16 WAV with a constant, non-silent square-ish pattern.
fn make_wav(sample_rate: u32, channels: u16, frames: u32) -> Vec<u8> {
    let data_len = frames * u32::from(channels) * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * u32::from(channels) * 2;
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = channels * 2;
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    let samples = frames * u32::from(channels);
    for index in 0..samples {
        let value: i16 = if (index / 32) % 2 == 0 { 8_000 } else { -8_000 };
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// Reads below the header window and near the tail probe for metadata; the
/// second streaming window starts inside this range.
fn is_streaming_window(start: u64) -> bool {
    (4_096..80_000).contains(&start)
}

#[test]
fn plays_pauses_resumes_seeks_and_stops() {
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);

    let first = running.output.render(4_410).expect("first render");
    assert!(peak(&first) > 0.05, "first audio is audible");
    let position = running.playback.position();
    assert!(
        position >= Duration::from_millis(85) && position <= Duration::from_millis(120),
        "position after 100 ms: {position:?}"
    );

    running.playback.pause().expect("pause");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::Paused)
    );
    let fade = running.output.render(1_000).expect("fade render");
    let tail = &fade[700 * 2..];
    assert!(
        tail.iter().all(|value| value.abs() < f32::EPSILON),
        "paused output fades to silence"
    );
    let paused_position = running.playback.position();
    let silent = running.output.render(512).expect("silent render");
    assert!(silent.iter().all(|value| value.abs() < f32::EPSILON));
    assert_eq!(
        running.playback.position(),
        paused_position,
        "position is frozen while paused"
    );

    running.playback.resume().expect("resume");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::Playing)
    );
    let resumed = running.output.render(1_000).expect("resumed render");
    assert!(peak(&resumed) > 0.01, "resumed audio is audible");

    running
        .playback
        .seek(Duration::from_millis(250))
        .expect("seek");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::Seeked {
            position: Duration::from_millis(250)
        }
    );
    let after_seek = render_audible_within(&running.output, 4_096)
        .expect("audio within 8 output buffers after Seeked (stale ring frames are dropped)");
    assert!(peak(&after_seek) > 0.01, "audio after seek is audible");
    let seek_position = running.playback.position();
    assert!(
        seek_position >= Duration::from_millis(250) && seek_position < Duration::from_millis(480),
        "position after seek: {seek_position:?}"
    );
    running.playback.stop();
}

#[test]
fn short_track_below_threshold_plays_then_ends() {
    let wav = make_wav(44_100, 2, 4_410);
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        MediaSource::new(Box::new(MemorySource::new(wav))),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::FirstSound,
        "EOS opens the gate when the track is shorter than the threshold"
    );
    let samples = running.output.render(4_410).expect("render track");
    assert!(peak(&samples) > 0.02, "short track is audible");
    assert_eq!(recv_event(&running.events), PipelineEvent::TrackEnded);
    assert!(matches!(
        running.events.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));
    running.playback.stop();
}

#[test]
fn resamples_hi_res_source_to_device_rate() {
    for rate in [48_000_u32, 44_100_u32] {
        let (backend, output) = TestOutputBackend::new(vec![stereo_config(rate)]);
        let running = start_pipeline(
            fixture_media("tone-flac24-192.flac"),
            PipelineConfig::local(),
            backend,
            output,
        );
        assert_eq!(
            running.output.next_stream().expect("stream opened"),
            stereo_config(rate)
        );
        assert_eq!(
            running.playback.info().sample_rate,
            192_000,
            "source rate is kept in info"
        );
        assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
        let samples = render_until_audible(&running.output);
        assert!(peak(&samples) > 0.05, "resampled output at {rate} Hz");
        running.playback.stop();
    }
}

#[test]
fn non_seekable_stream_refuses_seek() {
    let media = MediaSource::new(Box::new(MemorySource::non_seekable(fixture_bytes(
        "tone.wav",
    ))));
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(media, PipelineConfig::local(), backend, output);
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert!(!running.playback.info().seekable);
    let error = running
        .playback
        .seek(Duration::from_millis(100))
        .expect_err("seek is refused");
    assert_eq!(error.kind(), ProviderErrorKind::Unsupported);
    running.playback.stop();
}

struct BlockingReader {
    bytes: Vec<u8>,
    blocked: Option<mpsc::Sender<()>>,
}

#[async_trait]
impl AudioReader for BlockingReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if is_streaming_window(start) {
            if let Some(blocked) = self.blocked.take() {
                let _ = blocked.send(());
            }
            cancel.cancelled().await;
            return Err(ProviderError::cancelled());
        }
        let begin = usize::try_from(start).unwrap_or(self.bytes.len());
        if begin >= self.bytes.len() {
            return Ok(Vec::new());
        }
        let end = begin.saturating_add(length).min(self.bytes.len());
        Ok(self.bytes[begin..end].to_vec())
    }
}

#[test]
fn stop_cancels_blocked_source_read() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let bytes = fixture_bytes("tone.wav");
    let (blocked_tx, blocked_rx) = mpsc::channel();
    let reader = BlockingReader {
        bytes: bytes.clone(),
        blocked: Some(blocked_tx),
    };
    let external_cancel = CancellationToken::new();
    let source = AudioSource::new(
        Some(u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
        true,
        None,
        reader,
    );
    let media = MediaSource::from_audio_source(source, runtime.handle().clone(), &external_cancel);
    let (backend, output) = TestOutputBackend::accept_all();
    let (events_tx, events_rx) = mpsc::channel();
    let playback =
        AudioPipeline::start(media, PipelineConfig::local(), Box::new(backend), events_tx)
            .expect("pipeline starts");
    assert_eq!(
        output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    blocked_rx
        .recv_timeout(EVENT_TIMEOUT)
        .expect("decoder reaches the blocking read");
    let started = Instant::now();
    playback.stop();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "stop returns while a source read was blocked"
    );
    while let Ok(event) = events_rx.try_recv() {
        assert!(
            !matches!(event, PipelineEvent::Error(_)),
            "cancelled reads do not surface as pipeline errors"
        );
    }
    assert!(!external_cancel.is_cancelled(), "stop uses a child token");
}

struct FailingSource {
    bytes: Vec<u8>,
    failed_reads: Arc<AtomicUsize>,
}

impl RangeSource for FailingSource {
    fn length(&self) -> Option<u64> {
        Some(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
    }

    fn seekable(&self) -> bool {
        true
    }

    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
        if is_streaming_window(start) {
            self.failed_reads.fetch_add(1, Ordering::SeqCst);
            return Err(AudioError::source_error_kind(
                ProviderErrorKind::Network,
                "connection reset",
            ));
        }
        let begin = usize::try_from(start).unwrap_or(self.bytes.len());
        if begin >= self.bytes.len() {
            return Ok(Vec::new());
        }
        let end = begin.saturating_add(length).min(self.bytes.len());
        Ok(self.bytes[begin..end].to_vec())
    }
}

#[test]
fn mid_stream_network_failure_emits_error_and_stops() {
    let failed_reads = Arc::new(AtomicUsize::new(0));
    let source = FailingSource {
        bytes: fixture_bytes("tone.wav"),
        failed_reads: Arc::clone(&failed_reads),
    };
    let media = MediaSource::new(Box::new(source));
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(media, PipelineConfig::local(), backend, output);
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    let mut saw_first_sound = false;
    let error = loop {
        match recv_event(&running.events) {
            PipelineEvent::FirstSound => saw_first_sound = true,
            PipelineEvent::Error(error) => break error,
            other => {
                assert!(
                    matches!(other, PipelineEvent::StateChanged(_)),
                    "unexpected event before failure: {other:?}"
                );
            }
        }
    };
    assert!(saw_first_sound, "failure happens after playback starts");
    assert_eq!(error.kind(), ProviderErrorKind::Network);
    assert!(error.to_string().contains("connection reset"));
    assert!(matches!(
        running.events.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));
    running.playback.stop();
    assert_eq!(
        failed_reads.load(Ordering::SeqCst),
        1,
        "a source failure is reported once, with no retry loop"
    );
}

#[test]
fn xrun_device_loss_and_recovery_rebuilds_stream() {
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let first = running.output.render(4_410).expect("first render");
    assert!(peak(&first) > 0.05);
    let position_before_loss = running.playback.position();

    running.output.send_event(OutputEvent::Xrun).expect("xrun");
    running
        .output
        .send_event(OutputEvent::DeviceNotAvailable)
        .expect("device loss");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::DeviceUnavailable)
    );
    assert_eq!(running.playback.xruns(), 1);

    let fade = running.output.render(1_000).expect("fade render");
    assert!(
        fade[700 * 2..]
            .iter()
            .all(|value| value.abs() < f32::EPSILON),
        "device loss fades to silence"
    );
    let suspended_position = running.playback.position();
    let silent = running.output.render(512).expect("silent render");
    assert!(silent.iter().all(|value| value.abs() < f32::EPSILON));
    assert_eq!(running.playback.position(), suspended_position);

    running
        .output
        .send_event(OutputEvent::DeviceChanged)
        .expect("device change");
    assert_eq!(
        running.output.next_stream().expect("rebuilt stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::Playing)
    );
    let resumed = render_until_audible(&running.output);
    assert!(peak(&resumed) > 0.01, "audio resumes on the new device");
    assert!(
        running.playback.position() >= position_before_loss,
        "position continues after device recovery"
    );
    running.playback.stop();
}

#[test]
fn stream_invalidated_rebuilds_at_preserved_position() {
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let first = running.output.render(4_410).expect("first render");
    assert!(peak(&first) > 0.05);
    let position_before = running.playback.position();

    running
        .output
        .send_event(OutputEvent::StreamInvalidated)
        .expect("stream invalidation");
    assert_eq!(
        running.output.next_stream().expect("rebuilt stream opened"),
        stereo_config(44_100)
    );
    let resumed = render_until_audible(&running.output);
    assert!(peak(&resumed) > 0.01, "audio continues after rebuild");
    let position_after = running.playback.position();
    assert!(
        position_after >= position_before
            && position_after < position_before + Duration::from_millis(500),
        "position preserved: before={position_before:?} after={position_after:?}"
    );
    running.playback.stop();
}

#[test]
fn start_reports_unsupported_content_and_missing_device() {
    let (backend, _output) = TestOutputBackend::accept_all();
    let (events_tx, events_rx) = mpsc::channel();
    let error = AudioPipeline::start(
        MediaSource::new(Box::new(MemorySource::new(
            b"not an audio container".to_vec(),
        ))),
        PipelineConfig::local(),
        Box::new(backend),
        events_tx,
    )
    .expect_err("text is not audio");
    assert_eq!(error.kind(), ProviderErrorKind::Unsupported);
    assert!(matches!(
        events_rx.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));

    let (backend, _output) = TestOutputBackend::unavailable();
    let (events_tx, events_rx) = mpsc::channel();
    let error = AudioPipeline::start(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        Box::new(backend),
        events_tx,
    )
    .expect_err("missing output device");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(matches!(
        events_rx.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));
}

struct BoundedSource {
    bytes: Arc<Vec<u8>>,
    reads: Arc<Mutex<Vec<(u64, usize)>>>,
}

impl RangeSource for BoundedSource {
    fn length(&self) -> Option<u64> {
        Some(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
    }

    fn seekable(&self) -> bool {
        true
    }

    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
        self.reads
            .lock()
            .expect("read log lock")
            .push((start, length));
        assert!(
            length <= MediaSource::read_chunk_bytes(),
            "read request length {length} exceeds the 64 KiB window"
        );
        let begin = usize::try_from(start).unwrap_or(self.bytes.len());
        if begin >= self.bytes.len() {
            return Ok(Vec::new());
        }
        let end = begin.saturating_add(length).min(self.bytes.len());
        Ok(self.bytes[begin..end].to_vec())
    }
}

#[test]
fn streaming_reads_stay_bounded_for_long_track() {
    let bytes = make_wav(44_100, 2, 441_000);
    let total_bytes = bytes.len();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let source = BoundedSource {
        bytes: Arc::new(bytes),
        reads: Arc::clone(&reads),
    };
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        MediaSource::new(Box::new(source)),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let played = running.output.render(44_100).expect("render one second");
    assert!(peak(&played) > 0.05, "streamed audio is audible");

    let log = reads.lock().expect("read log lock");
    assert!(!log.is_empty(), "audio comes from ranged reads");
    assert!(
        log.iter()
            .all(|(_, length)| *length <= MediaSource::read_chunk_bytes()),
        "every ranged read is at most 64 KiB"
    );
    let fetched: usize = log.iter().map(|(_, length)| *length).sum();
    assert!(
        fetched < total_bytes / 2,
        "fetched {fetched} bytes out of {total_bytes}"
    );
    assert!(
        fetched <= 700_000,
        "fetched {fetched} bytes while only one second played"
    );
    drop(log);
    running.playback.stop();
}

struct BlockingOnceReader {
    bytes: Vec<u8>,
    blocked: Option<mpsc::Sender<()>>,
}

#[async_trait]
impl AudioReader for BlockingOnceReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if is_streaming_window(start)
            && let Some(blocked) = self.blocked.take()
        {
            let _ = blocked.send(());
            cancel.cancelled().await;
            return Err(ProviderError::cancelled());
        }
        let begin = usize::try_from(start).unwrap_or(self.bytes.len());
        if begin >= self.bytes.len() {
            return Ok(Vec::new());
        }
        let end = begin.saturating_add(length).min(self.bytes.len());
        Ok(self.bytes[begin..end].to_vec())
    }
}

#[test]
fn seek_cancels_blocked_source_read() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let bytes = fixture_bytes("tone.wav");
    let (blocked_tx, blocked_rx) = mpsc::channel();
    let reader = BlockingOnceReader {
        bytes: bytes.clone(),
        blocked: Some(blocked_tx),
    };
    let external_cancel = CancellationToken::new();
    let source = AudioSource::new(
        Some(u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
        true,
        None,
        reader,
    );
    let media = MediaSource::from_audio_source(source, runtime.handle().clone(), &external_cancel);
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(media, PipelineConfig::local(), backend, output);
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    blocked_rx
        .recv_timeout(EVENT_TIMEOUT)
        .expect("decoder reaches the blocking read");

    let started = Instant::now();
    running
        .playback
        .seek(Duration::from_millis(250))
        .expect("seek");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::Seeked {
            position: Duration::from_millis(250)
        }
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "seek cancels the blocked read instead of waiting for the provider timeout"
    );
    let after_seek = render_audible_within(&running.output, 4_096)
        .expect("audio after seek cancellation is audible");
    assert!(peak(&after_seek) > 0.01);
    let position = running.playback.position();
    assert!(
        position >= Duration::from_millis(250),
        "position reflects the seek target: {position:?}"
    );
    running.playback.stop();
    assert!(!external_cancel.is_cancelled());
}

struct BlockingProbeReader {
    blocked: Option<mpsc::Sender<()>>,
}

#[async_trait]
impl AudioReader for BlockingProbeReader {
    async fn read_range(
        &mut self,
        _start: u64,
        _length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if let Some(blocked) = self.blocked.take() {
            let _ = blocked.send(());
            cancel.cancelled().await;
            return Err(ProviderError::cancelled());
        }
        Ok(Vec::new())
    }
}

#[test]
fn start_cancellation_during_blocked_probe_returns_error() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let (blocked_tx, blocked_rx) = mpsc::channel();
    let source = AudioSource::new(
        Some(1_024),
        true,
        None,
        BlockingProbeReader {
            blocked: Some(blocked_tx),
        },
    );
    let cancel = CancellationToken::new();
    let media = MediaSource::from_audio_source(source, runtime.handle().clone(), &cancel);
    let (done_tx, done_rx) = mpsc::channel();
    let starter = thread::spawn(move || {
        let (backend, _output) = TestOutputBackend::accept_all();
        let (events_tx, _events_rx) = mpsc::channel();
        let result =
            AudioPipeline::start(media, PipelineConfig::local(), Box::new(backend), events_tx);
        let kind = match result {
            Ok(handle) => {
                handle.stop();
                None
            }
            Err(error) => Some(error.kind()),
        };
        let _ = done_tx.send(kind);
    });
    blocked_rx
        .recv_timeout(EVENT_TIMEOUT)
        .expect("probe read is blocked");
    cancel.cancel();
    let kind = done_rx
        .recv_timeout(EVENT_TIMEOUT)
        .expect("start returns after external cancellation");
    assert_eq!(kind, Some(ProviderErrorKind::Unavailable));
    starter.join().expect("starter thread joins");
}

struct GatedSource {
    bytes: Vec<u8>,
    released: Arc<(Mutex<bool>, Condvar)>,
    blocked: Option<mpsc::Sender<()>>,
}

impl RangeSource for GatedSource {
    fn length(&self) -> Option<u64> {
        Some(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
    }

    fn seekable(&self) -> bool {
        true
    }

    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
        if (4_096..170_000).contains(&start) {
            if let Some(blocked) = self.blocked.take() {
                let _ = blocked.send(());
            }
            let (lock, condvar) = &*self.released;
            let guard = lock.lock().expect("gate lock");
            let mut guard = condvar.wait_while(guard, |open| !*open).expect("gate wait");
            *guard = true;
            drop(guard);
        }
        let begin = usize::try_from(start).unwrap_or(self.bytes.len());
        if begin >= self.bytes.len() {
            return Ok(Vec::new());
        }
        let end = begin.saturating_add(length).min(self.bytes.len());
        Ok(self.bytes[begin..end].to_vec())
    }
}

#[test]
fn network_threshold_waits_for_buffer_before_first_sound() {
    let wav = make_wav(44_100, 2, 88_200);
    let released = Arc::new((Mutex::new(false), Condvar::new()));
    let (blocked_tx, blocked_rx) = mpsc::channel();
    let source = GatedSource {
        bytes: wav,
        released: Arc::clone(&released),
        blocked: Some(blocked_tx),
    };
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        MediaSource::new(Box::new(source)),
        PipelineConfig::network(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    blocked_rx
        .recv_timeout(EVENT_TIMEOUT)
        .expect("decoder buffers less than the network threshold and waits for data");
    assert!(
        matches!(running.events.try_recv(), Err(TryRecvError::Empty)),
        "FirstSound is not emitted before the 1 s network threshold"
    );
    let silent = running
        .output
        .render(1_024)
        .expect("render before threshold");
    assert!(
        silent.iter().all(|value| value.abs() < f32::EPSILON),
        "gate stays closed before the threshold"
    );
    assert_eq!(running.playback.position(), Duration::ZERO);

    {
        let (lock, condvar) = &*released;
        let mut open = lock.lock().expect("gate lock");
        *open = true;
        drop(open);
        condvar.notify_all();
    }
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let audible = render_until_audible(&running.output);
    assert!(
        peak(&audible) > 0.01,
        "network stream starts after threshold"
    );
    running.playback.stop();
}

#[test]
fn resampled_track_drains_to_track_ended() {
    let (backend, output) = TestOutputBackend::new(vec![stereo_config(48_000)]);
    let running = start_pipeline(
        fixture_media("tone-flac24-192.flac"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(48_000)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let mut audible = false;
    let mut ended = false;
    let deadline = Instant::now() + EVENT_TIMEOUT;
    while Instant::now() < deadline {
        match running.events.try_recv() {
            Ok(PipelineEvent::TrackEnded) => {
                ended = true;
                break;
            }
            Ok(other) => assert!(
                matches!(other, PipelineEvent::FirstSound),
                "unexpected event before TrackEnded: {other:?}"
            ),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => break,
        }
        let Ok(samples) = running.output.render(2_400) else {
            break;
        };
        if peak(&samples) > 0.01 {
            audible = true;
        }
        thread::yield_now();
    }
    assert!(ended, "resampled track ends within the event timeout");
    assert!(audible, "resampled audio is audible before the track ends");
    assert!(matches!(
        running.events.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));
    running.playback.stop();
}

#[test]
fn fatal_output_error_emits_error_and_stops() {
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    running
        .output
        .send_event(OutputEvent::Fatal(AudioError::unavailable("device lost")))
        .expect("fatal output error");
    let error = match recv_event(&running.events) {
        PipelineEvent::Error(error) => Some(error),
        _ => None,
    }
    .expect("fatal output error emits Error");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("device lost"));
    assert!(matches!(
        running.events.recv_timeout(EVENT_TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    ));
    running.playback.stop();
}

#[test]
fn stream_invalidated_while_paused_stays_paused() {
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(
        fixture_media("tone.wav"),
        PipelineConfig::local(),
        backend,
        output,
    );
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let first = running.output.render(4_410).expect("first render");
    assert!(peak(&first) > 0.05);
    running.playback.pause().expect("pause");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::Paused)
    );
    let _fade = running.output.render(1_000).expect("fade render");
    let _silent = running.output.render(512).expect("silent render");
    let paused_position = running.playback.position();

    running
        .output
        .send_event(OutputEvent::StreamInvalidated)
        .expect("stream invalidation");
    assert_eq!(
        running.output.next_stream().expect("rebuilt stream opened"),
        stereo_config(44_100)
    );
    let rebuilt_silence = running.output.render(512).expect("silent rebuilt render");
    assert!(
        rebuilt_silence
            .iter()
            .all(|value| value.abs() < f32::EPSILON),
        "rebuilt stream stays silent while paused"
    );
    assert_eq!(running.playback.position(), paused_position);
    running.playback.resume().expect("resume");
    assert_eq!(
        recv_event(&running.events),
        PipelineEvent::StateChanged(PipelineState::Playing)
    );
    let resumed = render_until_audible(&running.output);
    assert!(peak(&resumed) > 0.01);
    running.playback.stop();
}

#[test]
fn configured_ramp_duration_is_used() {
    let config = PipelineConfig {
        ramp_duration: Duration::from_millis(100),
        ..PipelineConfig::local()
    };
    let (backend, output) = TestOutputBackend::accept_all();
    let running = start_pipeline(fixture_media("tone.wav"), config, backend, output);
    assert_eq!(
        running.output.next_stream().expect("stream opened"),
        stereo_config(44_100)
    );
    assert_eq!(recv_event(&running.events), PipelineEvent::FirstSound);
    let first = running.output.render(512).expect("first ramp render");
    assert!(
        peak(&first) < 0.08,
        "100 ms ramp keeps the first buffer quiet (peak {})",
        peak(&first)
    );
    let later = running.output.render(4_096).expect("late ramp render");
    assert!(
        peak(&later) > 0.15,
        "audio reaches full gain after the configured ramp"
    );
    running.playback.stop();
}
