//! Read-only ranged reader over an original local audio file. Each read is
//! bounded by the caller's requested length; M4 audio callers request bounded
//! chunks.

use std::io::SeekFrom;

use async_trait::async_trait;
use deezly_domain::error::ProviderError;
use deezly_domain::provider::AudioReader;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::sync::CancellationToken;

use crate::check_cancel;

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) struct FileAudioReader {
    file: File,
}

impl FileAudioReader {
    pub(super) const fn new(file: File) -> Self {
        Self { file }
    }
}

#[async_trait]
impl AudioReader for FileAudioReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        check_cancel(cancel)?;
        if length == 0 {
            return Ok(Vec::new());
        }
        self.file
            .seek(SeekFrom::Start(start))
            .await
            .map_err(ProviderError::unavailable)?;
        let limit = u64::try_from(length).unwrap_or(u64::MAX);
        let mut buffer = Vec::new();
        let mut limited = (&mut self.file).take(limit);
        limited
            .read_to_end(&mut buffer)
            .await
            .map_err(ProviderError::unavailable)?;
        check_cancel(cancel)?;
        Ok(buffer)
    }
}
