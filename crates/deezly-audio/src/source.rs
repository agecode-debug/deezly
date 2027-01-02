//! Seekable buffered media source over ranged async provider reads (ADR 0005).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use deezly_domain::error::ProviderError;
use deezly_domain::provider::AudioSource;
use symphonia::core::io::MediaSource as SymphoniaMediaSource;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use crate::error::{AudioError, io_error};

/// Maximum bytes fetched or buffered in memory per ranged read.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) const READ_CHUNK_BYTES: usize = 64 * 1024;

/// Synchronous ranged byte source consumed by [`MediaSource`].
///
/// Implementations must return fewer bytes only at end of stream and an empty
/// vector at or past the end. A non-seekable source returns data for sequential
/// reads starting at offset 0; seeks are refused by [`MediaSource`].
pub trait RangeSource: Send + Sync {
    /// Declared total length in bytes when known.
    fn length(&self) -> Option<u64>;

    /// Whether ranged reads from arbitrary offsets are supported.
    fn seekable(&self) -> bool;

    /// Reads up to `length` bytes starting at `start`.
    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError>;
}

/// Seekable, memory-bounded [`Read`] + [`Seek`] adapter for Symphonia.
///
/// The current window holds at most one 64 KiB chunk; moving out
/// of the window (sequential read or seek) fetches a new ranged read. The whole
/// track is never loaded in memory. A non-seekable source supports sequential
/// reads and returns an unsupported error for a seek to another position.
pub struct MediaSource {
    inner: Box<dyn RangeSource>,
    length: Option<u64>,
    seekable: bool,
    pos: u64,
    window: Vec<u8>,
    window_start: u64,
    window_valid: usize,
    eof: bool,
    cancel: Option<CancellationToken>,
    read_cancel: Option<ReadCancel>,
}

/// Cancellation handle for one in-flight async read.
///
/// Cancelling the pending read replaces the current child token and cancels the
/// old one, so the next read starts with a fresh token while the pipeline
/// lifetime token still cancels everything on stop.
#[derive(Debug, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct ReadCancel {
    lifetime: CancellationToken,
    current: Arc<Mutex<CancellationToken>>,
}

impl ReadCancel {
    fn new(lifetime: CancellationToken) -> Self {
        let current = lifetime.child_token();
        Self {
            lifetime,
            current: Arc::new(Mutex::new(current)),
        }
    }

    fn current(&self) -> CancellationToken {
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Cancels the read that is currently in flight; later reads use a fresh token.
    pub(crate) fn cancel_pending(&self) {
        let next = self.lifetime.child_token();
        let old = {
            let mut guard = self
                .current
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::replace(&mut *guard, next)
        };
        old.cancel();
    }
}

impl MediaSource {
    /// Wraps a ranged byte source in the buffered media window.
    pub fn new(inner: Box<dyn RangeSource>) -> Self {
        let length = inner.length();
        let seekable = inner.seekable();
        Self {
            inner,
            length,
            seekable,
            pos: 0,
            window: Vec::new(),
            window_start: 0,
            window_valid: 0,
            eof: false,
            cancel: None,
            read_cancel: None,
        }
    }

    /// Wraps a domain [`AudioSource`] for async ranged reads on `runtime`.
    ///
    /// Call this on a dedicated non-runtime thread (the decoder thread): the
    /// adapter drives `AudioSource::read_range` through `runtime.block_on`.
    /// Cancelling `cancel` aborts in-flight reads; the audio pipeline also
    /// cancels a child token on stop so a blocked read cannot stall shutdown.
    #[must_use]
    pub fn from_audio_source(
        source: AudioSource,
        runtime: Handle,
        cancel: &CancellationToken,
    ) -> Self {
        let pipeline_cancel = cancel.child_token();
        let read_cancel = ReadCancel::new(pipeline_cancel.clone());
        let mut media = Self::new(Box::new(AsyncRangeSource::with_read_cancel(
            source,
            runtime,
            pipeline_cancel.clone(),
            read_cancel.clone(),
        )));
        media.cancel = Some(pipeline_cancel);
        media.read_cancel = Some(read_cancel);
        media
    }

    /// Cancellation token shared with an async source adapter, when present.
    pub(crate) fn cancel_token(&self) -> Option<CancellationToken> {
        self.cancel.clone()
    }

    /// Handle that cancels only the in-flight async read, when present.
    pub(crate) fn read_cancel(&self) -> Option<ReadCancel> {
        self.read_cancel.clone()
    }

    /// Declared stream length in bytes when known.
    #[must_use]
    pub const fn length(&self) -> Option<u64> {
        self.length
    }

    /// Whether seeks are supported.
    #[must_use]
    pub const fn seekable(&self) -> bool {
        self.seekable
    }

    /// Number of bytes fetched and buffered per ranged read.
    #[must_use]
    pub const fn read_chunk_bytes() -> usize {
        READ_CHUNK_BYTES
    }

    fn window_end(&self) -> u64 {
        self.window_start
            .saturating_add(u64::try_from(self.window_valid).unwrap_or(u64::MAX))
    }

    fn fill_window(&mut self) -> Result<bool, AudioError> {
        if self.eof {
            return Ok(false);
        }
        let mut data = self.inner.read_range(self.pos, READ_CHUNK_BYTES)?;
        if data.len() > READ_CHUNK_BYTES {
            data.truncate(READ_CHUNK_BYTES);
        }
        let valid = data.len();
        if valid == 0 {
            self.eof = true;
            self.window_valid = 0;
            self.window_start = self.pos;
            return Ok(false);
        }
        if valid < READ_CHUNK_BYTES {
            self.eof = true;
        }
        self.window = data;
        self.window_start = self.pos;
        self.window_valid = valid;
        Ok(true)
    }

    fn resolve_seek(&self, style: SeekFrom) -> io::Result<u64> {
        let target: i128 = match style {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::Current(delta) => i128::from(self.pos) + i128::from(delta),
            SeekFrom::End(delta) => {
                let Some(length) = self.length else {
                    return Err(io_error(AudioError::unsupported(
                        "stream byte length is unknown",
                    )));
                };
                i128::from(length) + i128::from(delta)
            }
        };
        u64::try_from(target).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek target is outside the stream range",
            )
        })
    }
}

impl fmt::Debug for MediaSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MediaSource")
            .field("length", &self.length)
            .field("seekable", &self.seekable)
            .field("position", &self.pos)
            .field("window_start", &self.window_start)
            .field("window_valid", &self.window_valid)
            .finish_non_exhaustive()
    }
}

impl Read for MediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut written = 0usize;
        while written < buf.len() {
            if self.pos >= self.window_start && self.pos < self.window_end() {
                let offset = usize::try_from(self.pos - self.window_start).map_err(|_| {
                    io_error(AudioError::invalid_content("media window offset overflow"))
                })?;
                let available = self.window_valid.saturating_sub(offset);
                let take = available.min(buf.len() - written);
                let source = self.window.get(offset..offset + take).ok_or_else(|| {
                    io_error(AudioError::invalid_content(
                        "media window is shorter than declared",
                    ))
                })?;
                buf[written..written + take].copy_from_slice(source);
                self.pos = self
                    .pos
                    .saturating_add(u64::try_from(take).unwrap_or(u64::MAX));
                written += take;
                continue;
            }
            let filled = self.fill_window().map_err(io_error)?;
            if !filled {
                break;
            }
        }
        Ok(written)
    }
}

impl Seek for MediaSource {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let target = self.resolve_seek(style)?;
        if !self.seekable && target != self.pos {
            return Err(io_error(AudioError::unsupported("stream is not seekable")));
        }
        if target != self.pos {
            self.pos = target;
            self.window_valid = 0;
            self.window_start = target;
            self.eof = false;
        }
        Ok(self.pos)
    }
}

impl SymphoniaMediaSource for MediaSource {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.length
    }
}

/// [`RangeSource`] adapter over an async domain [`AudioSource`].
#[derive(Debug)]
pub struct AsyncRangeSource {
    source: AudioSource,
    runtime: Handle,
    cancel: CancellationToken,
    read_cancel: ReadCancel,
}

impl AsyncRangeSource {
    /// Creates an adapter that performs ranged reads on `runtime` with `cancel`.
    #[must_use]
    pub fn new(source: AudioSource, runtime: Handle, cancel: CancellationToken) -> Self {
        let read_cancel = ReadCancel::new(cancel.clone());
        Self::with_read_cancel(source, runtime, cancel, read_cancel)
    }

    const fn with_read_cancel(
        source: AudioSource,
        runtime: Handle,
        cancel: CancellationToken,
        read_cancel: ReadCancel,
    ) -> Self {
        Self {
            source,
            runtime,
            cancel,
            read_cancel,
        }
    }
}

impl RangeSource for AsyncRangeSource {
    fn length(&self) -> Option<u64> {
        self.source.length()
    }

    fn seekable(&self) -> bool {
        self.source.seekable()
    }

    fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
        if self.cancel.is_cancelled() {
            return Err(AudioError::source_error_kind(
                deezly_domain::error::ProviderErrorKind::Unavailable,
                "audio read cancelled",
            ));
        }
        if length == 0 {
            return Ok(Vec::new());
        }
        let cancel = self.read_cancel.current();
        if cancel.is_cancelled() {
            return Err(AudioError::source_error_kind(
                deezly_domain::error::ProviderErrorKind::Unavailable,
                "audio read cancelled",
            ));
        }
        let start_result = self.runtime.block_on(self.source.read_range(
            start,
            length.min(READ_CHUNK_BYTES),
            &cancel,
        ));
        match start_result {
            Ok(bytes) => Ok(bytes),
            Err(error) => Err(map_provider_error(&error)),
        }
    }
}

fn map_provider_error(error: &ProviderError) -> AudioError {
    let detail = error.to_string();
    match error.kind() {
        deezly_domain::error::ProviderErrorKind::Unsupported => {
            AudioError::unsupported(format!("audio source: {detail}"))
        }
        deezly_domain::error::ProviderErrorKind::InvalidContent => {
            AudioError::invalid_content(format!("audio source: {detail}"))
        }
        kind => AudioError::source_error_kind(kind, detail),
    }
}

impl From<ProviderError> for AudioError {
    fn from(error: ProviderError) -> Self {
        map_provider_error(&error)
    }
}

#[cfg(test)]
mod tests {
    use deezly_domain::provider::AudioReader;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::test_support::MemoryRangeSource;

    fn pattern(length: usize) -> Vec<u8> {
        (0..length)
            .map(|index| u8::try_from(index % 251).unwrap_or(0))
            .collect()
    }

    #[test]
    fn sequential_reads_cross_window_boundaries_without_loading_the_track() {
        let bytes = pattern(READ_CHUNK_BYTES * 3 + 777);
        let source = MemoryRangeSource::new(bytes.clone());
        let log = source.read_log();
        let mut media = MediaSource::new(Box::new(source));
        let mut first = [0u8; 32];
        media.read_exact(&mut first).expect("small read");
        assert_eq!(&first[..], &bytes[..32]);
        {
            let log = log.lock().expect("read log");
            assert_eq!(log.len(), 1);
            assert_eq!(log[0].0, 0);
            assert!(log[0].1 <= READ_CHUNK_BYTES);
            drop(log);
        }
        media.seek(SeekFrom::Start(0)).expect("rewind");
        let mut all = vec![0u8; bytes.len()];
        let mut offset = 0usize;
        while offset < all.len() {
            let step = (all.len() - offset).min(1_113);
            media
                .read_exact(&mut all[offset..offset + step])
                .expect("read");
            offset += step;
        }
        assert_eq!(all, bytes);
        let log = log.lock().expect("read log");
        assert!(log.iter().all(|(_, length)| *length <= READ_CHUNK_BYTES));
        let fetched = log.len();
        assert!((4..=8).contains(&fetched), "fetched chunks={fetched}");
        drop(log);
        assert_eq!(media.length(), Some(bytes.len() as u64));
    }

    #[test]
    fn seek_fetches_a_new_range_at_the_target_offset() {
        let bytes = pattern(READ_CHUNK_BYTES * 3);
        let source = MemoryRangeSource::new(bytes.clone());
        let log = source.read_log();
        let mut media = MediaSource::new(Box::new(source));
        media
            .seek(SeekFrom::Start(READ_CHUNK_BYTES as u64 + 9))
            .expect("seek");
        let mut buffer = [0u8; 16];
        media.read_exact(&mut buffer).expect("read after seek");
        assert_eq!(
            &buffer[..],
            &bytes[READ_CHUNK_BYTES + 9..READ_CHUNK_BYTES + 25]
        );
        {
            let log = log.lock().expect("read log");
            assert_eq!(log.len(), 1);
            assert_eq!(log[0].0, READ_CHUNK_BYTES as u64 + 9);
            drop(log);
        }
        let end = media.seek(SeekFrom::End(-5)).expect("seek from end");
        assert_eq!(end, bytes.len() as u64 - 5);
        let mut tail = [0u8; 5];
        media.read_exact(&mut tail).expect("tail read");
        assert_eq!(&tail[..], &bytes[bytes.len() - 5..]);

        let current = media.seek(SeekFrom::Current(-2)).expect("relative seek");
        assert_eq!(current, bytes.len() as u64 - 2);
        media.seek(SeekFrom::Start(1)).expect("rewind");
        assert!(media.seek(SeekFrom::Current(-100)).is_err());
    }

    #[test]
    fn non_seekable_source_reads_sequentially_and_refuses_seeks() {
        let bytes = pattern(200_000);
        let source = MemoryRangeSource::non_seekable(bytes.clone());
        let mut media = MediaSource::new(Box::new(source));
        assert!(!media.seekable());
        let mut buffer = [0u8; 64];
        media.read_exact(&mut buffer).expect("sequential read");
        assert_eq!(&buffer[..], &bytes[..64]);
        let error = media.seek(SeekFrom::Start(10)).expect_err("seek refused");
        let typed = crate::error::typed_from_io(&error).expect("typed error");
        assert_eq!(
            typed.kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
        assert_eq!(media.stream_position().expect("no-op seek allowed"), 64);
        let mut rest = vec![0u8; bytes.len() - 64];
        media
            .read_exact(&mut rest)
            .expect("remaining sequential read");
        assert_eq!(&rest[..], &bytes[64..]);
    }

    #[test]
    fn unknown_length_refuses_end_relative_seek() {
        struct UnknownLength(Vec<u8>);
        impl RangeSource for UnknownLength {
            fn length(&self) -> Option<u64> {
                None
            }
            fn seekable(&self) -> bool {
                true
            }
            fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
                let start = usize::try_from(start).unwrap_or(self.0.len());
                if start >= self.0.len() {
                    return Ok(Vec::new());
                }
                let end = start.saturating_add(length).min(self.0.len());
                Ok(self.0[start..end].to_vec())
            }
        }
        let mut media = MediaSource::new(Box::new(UnknownLength(pattern(128))));
        let error = media.seek(SeekFrom::End(-4)).expect_err("unknown length");
        assert_eq!(error.kind(), io::ErrorKind::Other);
        let typed = crate::error::typed_from_io(&error).expect("typed");
        assert_eq!(
            typed.kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
    }

    #[test]
    fn source_failures_surface_as_typed_errors() {
        let failure = AudioError::source_error_kind(
            deezly_domain::error::ProviderErrorKind::Network,
            "connection reset",
        );
        let source = MemoryRangeSource::failing_after(pattern(1000), 1, failure.clone());
        let mut media = MediaSource::new(Box::new(source));
        let mut buffer = [0u8; 16];
        let error = media.read(&mut buffer).expect_err("source failure");
        assert_eq!(crate::error::typed_from_io(&error), Some(failure));
    }

    struct SliceReader {
        bytes: Vec<u8>,
    }

    #[async_trait::async_trait]
    impl AudioReader for SliceReader {
        async fn read_range(
            &mut self,
            start: u64,
            length: usize,
            cancel: &CancellationToken,
        ) -> Result<Vec<u8>, ProviderError> {
            if cancel.is_cancelled() {
                return Err(ProviderError::cancelled());
            }
            let start = usize::try_from(start).unwrap_or(self.bytes.len());
            if start >= self.bytes.len() {
                return Ok(Vec::new());
            }
            let end = start.saturating_add(length).min(self.bytes.len());
            Ok(self.bytes[start..end].to_vec())
        }
    }

    #[test]
    fn async_range_source_reads_through_the_runtime_and_honours_cancellation() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime");
        let source = AudioSource::new(
            Some(1024),
            true,
            None,
            SliceReader {
                bytes: pattern(1024),
            },
        );
        let cancel = CancellationToken::new();
        let mut adapter = AsyncRangeSource::new(source, runtime.handle().clone(), cancel.clone());
        let bytes = adapter.read_range(10, 20).expect("ranged read");
        assert_eq!(bytes, pattern(1024)[10..30].to_vec());
        assert_eq!(adapter.length(), Some(1024));
        assert!(adapter.seekable());
        cancel.cancel();
        let error = adapter.read_range(0, 10).expect_err("cancelled read");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
    }
}
