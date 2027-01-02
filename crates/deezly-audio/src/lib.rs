//! Audio decoding, resampling, gain and output pipeline (ADR 0003, ADR 0005).
//!
//! The crate decodes provider or local [`AudioSource`](deezly_domain::provider::AudioSource)
//! bytes in memory through a bounded [`MediaSource`] window,
//! runs Symphonia on a dedicated decoder thread, resamples with rubato only
//! when the output device rejects the source rate, writes interleaved `f32`
//! samples into a lock-free `rtrb` ring of at most 2 s, and feeds a cpal
//! output stream through a software gain stage. Nothing in this crate knows
//! about providers, stream decryption, or disk persistence; audio stays in
//! memory.

pub(crate) mod decode;
pub(crate) mod error;
pub(crate) mod gain;
pub(crate) mod output;
pub(crate) mod pipeline;
pub(crate) mod resample;
pub(crate) mod ring;
pub(crate) mod source;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use decode::AudioInfo;
pub use error::AudioError;
pub use output::{
    CpalBackend, OutputBackend, OutputConfig, OutputEvent, OutputRequest, OutputStream,
    RenderCallback,
};
pub use pipeline::{
    AudioPipeline, LOCAL_START_THRESHOLD, NETWORK_START_THRESHOLD, PipelineConfig, PipelineEvent,
    PipelineHandle, PipelineState,
};
pub use source::{AsyncRangeSource, MediaSource, RangeSource};

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use crate::error::AudioError;
    use crate::source::RangeSource;

    #[expect(
        clippy::redundant_pub_crate,
        reason = "crate-internal item in a private module; pub would trip unreachable_pub"
    )]
    pub(crate) fn fixture_bytes(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name);
        std::fs::read(&path).expect("fixture file is readable")
    }

    #[expect(
        clippy::redundant_pub_crate,
        reason = "crate-internal item in a private module; pub would trip unreachable_pub"
    )]
    pub(crate) struct MemoryRangeSource {
        pub(crate) bytes: Vec<u8>,
        pub(crate) seekable: bool,
        pub(crate) fail_after_reads: Option<usize>,
        pub(crate) failure: Option<AudioError>,
        pub(crate) reads: Arc<Mutex<Vec<(u64, usize)>>>,
    }

    impl MemoryRangeSource {
        pub(crate) fn new(bytes: Vec<u8>) -> Self {
            Self {
                bytes,
                seekable: true,
                fail_after_reads: None,
                failure: None,
                reads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        pub(crate) fn non_seekable(bytes: Vec<u8>) -> Self {
            Self {
                seekable: false,
                ..Self::new(bytes)
            }
        }

        pub(crate) fn failing_after(bytes: Vec<u8>, reads: usize, failure: AudioError) -> Self {
            Self {
                bytes,
                seekable: true,
                fail_after_reads: Some(reads),
                failure: Some(failure),
                reads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        pub(crate) fn read_log(&self) -> Arc<Mutex<Vec<(u64, usize)>>> {
            Arc::clone(&self.reads)
        }
    }

    impl RangeSource for MemoryRangeSource {
        fn length(&self) -> Option<u64> {
            Some(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
        }

        fn seekable(&self) -> bool {
            self.seekable
        }

        fn read_range(&mut self, start: u64, length: usize) -> Result<Vec<u8>, AudioError> {
            let mut log = self.reads.lock().expect("test read log lock");
            log.push((start, length));
            let call_index = log.len();
            drop(log);
            if let Some(limit) = self.fail_after_reads
                && call_index >= limit
            {
                return Err(self.failure.clone().unwrap_or_else(|| {
                    AudioError::source_error_kind(
                        deezly_domain::error::ProviderErrorKind::Network,
                        "synthetic source failure",
                    )
                }));
            }
            let len = self.bytes.len();
            let start = usize::try_from(start).unwrap_or(len);
            if start >= len || length == 0 {
                return Ok(Vec::new());
            }
            let end = start.saturating_add(length).min(len);
            Ok(self.bytes[start..end].to_vec())
        }
    }
}
