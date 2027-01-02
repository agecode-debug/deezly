//! In-memory test doubles exposed when the `testing` feature is enabled.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::AudioError;
use crate::output::{
    OutputBackend, OutputConfig, OutputEvent, OutputRequest, OutputStream, RenderCallback,
};
use crate::source::RangeSource;

/// In-memory ranged source used by tests and other crates' fixtures.
#[derive(Debug, Clone)]
pub struct MemorySource {
    bytes: Arc<Vec<u8>>,
    seekable: bool,
}

impl MemorySource {
    /// Creates a seekable source over `bytes`.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes: Arc::new(bytes),
            seekable: true,
        }
    }

    /// Creates a non-seekable source over `bytes`.
    #[must_use]
    pub fn non_seekable(bytes: Vec<u8>) -> Self {
        Self {
            bytes: Arc::new(bytes),
            seekable: false,
        }
    }
}

impl RangeSource for MemorySource {
    fn length(&self) -> Option<u64> {
        Some(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
    }

    fn seekable(&self) -> bool {
        self.seekable
    }

    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
        let len = self.bytes.len();
        let start = usize::try_from(start).unwrap_or(len);
        if start >= len || length == 0 {
            return Ok(Vec::new());
        }
        let end = start.saturating_add(length).min(len);
        Ok(self.bytes[start..end].to_vec())
    }
}

struct CurrentStream {
    id: u64,
    config: OutputConfig,
    render: RenderCallback,
}

#[derive(Default)]
struct MockState {
    current: Option<CurrentStream>,
    events: Option<Sender<OutputEvent>>,
    next_id: u64,
}

struct MockStream {
    state: Arc<Mutex<MockState>>,
    id: u64,
}

impl Drop for MockStream {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock()
            && state
                .current
                .as_ref()
                .is_some_and(|current| current.id == self.id)
        {
            state.current = None;
        }
    }
}

impl OutputStream for MockStream {}

/// Test output backend that lets the test drive render callbacks and inject events.
pub struct TestOutputBackend {
    supported: Vec<OutputConfig>,
    unavailable: bool,
    opened: Sender<OutputConfig>,
    state: Arc<Mutex<MockState>>,
}

/// Test-side controller for [`TestOutputBackend`].
pub struct TestOutputHandle {
    opened: Receiver<OutputConfig>,
    state: Arc<Mutex<MockState>>,
}

impl TestOutputBackend {
    /// Creates a backend that accepts any requested source format.
    #[must_use]
    pub fn accept_all() -> (Self, TestOutputHandle) {
        Self::new(Vec::new())
    }

    /// Creates a backend limited to `supported` configurations.
    ///
    /// Selection mirrors the production preference: source rate and channel
    /// count first, then 48 kHz, then 44.1 kHz; mono may map to stereo.
    #[must_use]
    pub fn new(supported: Vec<OutputConfig>) -> (Self, TestOutputHandle) {
        let (opened_tx, opened_rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(MockState::default()));
        (
            Self {
                supported,
                unavailable: false,
                opened: opened_tx,
                state: Arc::clone(&state),
            },
            TestOutputHandle {
                opened: opened_rx,
                state,
            },
        )
    }

    /// Creates a backend that reports no output device.
    #[must_use]
    pub fn unavailable() -> (Self, TestOutputHandle) {
        let (mut backend, handle) = Self::new(Vec::new());
        backend.unavailable = true;
        (backend, handle)
    }
}

impl OutputBackend for TestOutputBackend {
    fn select_config(&mut self, request: &OutputRequest) -> Result<OutputConfig, AudioError> {
        if self.unavailable {
            return Err(AudioError::unavailable("no output device"));
        }
        if request.source_rate == 0 || request.source_channels == 0 {
            return Err(AudioError::unavailable("invalid output request"));
        }
        if self.supported.is_empty() {
            return Ok(OutputConfig {
                sample_rate: request.source_rate,
                channels: request.source_channels,
            });
        }
        let mut channel_candidates = vec![request.source_channels];
        if request.source_channels == 1 {
            channel_candidates.push(2);
        }
        let rate_candidates = [request.source_rate, 48_000, 44_100];
        for channels in channel_candidates {
            for rate in rate_candidates {
                let candidate = OutputConfig {
                    sample_rate: rate,
                    channels,
                };
                if self.supported.contains(&candidate) {
                    return Ok(candidate);
                }
            }
        }
        Err(AudioError::unavailable("no supported output configuration"))
    }

    fn open_stream(
        &mut self,
        config: &OutputConfig,
        render: RenderCallback,
        events: Sender<OutputEvent>,
    ) -> Result<Box<dyn OutputStream>, AudioError> {
        if self.unavailable {
            return Err(AudioError::unavailable("no output device"));
        }
        if !self.supported.is_empty() && !self.supported.contains(config) {
            return Err(AudioError::unavailable(
                "test output configuration is not supported",
            ));
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| AudioError::unavailable("test output state is poisoned"))?;
        state.next_id = state.next_id.wrapping_add(1);
        let id = state.next_id;
        state.events = Some(events);
        state.current = Some(CurrentStream {
            id,
            config: *config,
            render,
        });
        drop(state);
        let _ = self.opened.send(*config);
        Ok(Box::new(MockStream {
            state: Arc::clone(&self.state),
            id,
        }))
    }
}

impl TestOutputHandle {
    /// Blocks until the backend opens its next output stream.
    pub fn next_stream(&self) -> Result<OutputConfig, AudioError> {
        self.opened
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| AudioError::unavailable("timed out waiting for test output stream"))
    }

    /// Renders `frames` frames through the active stream callback, returning interleaved samples.
    ///
    /// Returns an error when no stream is currently open (for example after
    /// the stream was dropped on rebuild).
    #[expect(
        clippy::significant_drop_tightening,
        reason = "the test double serializes render callbacks with stream open and close"
    )]
    pub fn render(&self, frames: usize) -> Result<Vec<f32>, AudioError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| AudioError::unavailable("test output state is poisoned"))?;
        let current = state
            .current
            .as_mut()
            .ok_or_else(|| AudioError::unavailable("test output stream is not open"))?;
        let channels = usize::from(current.config.channels);
        let mut buffer = vec![0.0f32; frames.saturating_mul(channels)];
        (current.render)(&mut buffer);
        Ok(buffer)
    }

    /// Sends an output event as the backend error callback would.
    pub fn send_event(&self, event: OutputEvent) -> Result<(), AudioError> {
        let state = self
            .state
            .lock()
            .map_err(|_| AudioError::unavailable("test output state is poisoned"))?;
        let sender = state
            .events
            .clone()
            .ok_or_else(|| AudioError::unavailable("test output has no event channel"))?;
        drop(state);
        sender
            .send(event)
            .map_err(|_| AudioError::unavailable("pipeline event receiver is closed"))
    }
}

impl std::fmt::Debug for TestOutputBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TestOutputBackend")
            .field("supported", &self.supported)
            .field("unavailable", &self.unavailable)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for TestOutputHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TestOutputHandle")
            .finish_non_exhaustive()
    }
}
