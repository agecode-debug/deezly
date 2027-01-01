//! In-memory Symphonia decode check for the isolated Deezer probe.
//! Decrypted bytes stay in memory only: SecretBuffer wipes them on drop,
//! and Symphonia reads them through an in-memory cursor. No disk output.

use std::fmt;
use std::io::Cursor;

use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use zeroize::Zeroize;

/// Audio bytes that wipe themselves on drop and never print.
pub struct SecretBuffer(Vec<u8>);

impl SecretBuffer {
    /// Wraps decrypted audio bytes kept in memory only.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Borrows the audio bytes for comparison.
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl AsRef<[u8]> for SecretBuffer {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBuffer {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for SecretBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED audio bytes]")
    }
}

/// Whether an unexpected EOF from the decoder is accepted as the end of a
/// deliberately bounded prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EofPolicy {
    /// Any decoder read error, including unexpected EOF, fails the decode;
    /// used for a complete track fetched in memory.
    RejectTruncated,
    /// Unexpected EOF ends the decode when at least one audio sample was decoded.
    AcceptTruncatedPrefix,
}

/// Safe decode observations (no audio content).
pub struct DecodeSummary {
    /// Audio packets decoded.
    pub packets: u64,
    /// Interleaved samples decoded.
    pub samples: u64,
    /// Sample rate, when known.
    pub sample_rate: Option<u32>,
    /// Channel count, when known.
    pub channels: Option<usize>,
    /// Decoded duration in seconds, when known.
    pub duration_seconds: Option<f64>,
    /// Codec identifier from Symphonia.
    pub codec: String,
    /// True when the bounded prefix ended with an unexpected EOF after audio
    /// packets were decoded (the stream was truncated by the probe range).
    pub prefix_truncated: bool,
}

/// Decodes an in-memory audio buffer with Symphonia; returns counts only.
pub fn decode_in_memory(
    buffer: SecretBuffer,
    format_hint: &str,
    eof_policy: EofPolicy,
) -> Result<DecodeSummary, String> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(buffer)), Default::default());
    let mut hint = Hint::new();
    if !format_hint.is_empty() {
        hint.with_extension(format_hint);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, Default::default(), Default::default())
        .map_err(|_| "Symphonia could not recognise valid audio bytes".to_string())?;

    let (track_id, sample_rate, channels, codec, mut decoder) = {
        let track = format
            .tracks()
            .iter()
            .find(|track| {
                track
                    .codec_params
                    .as_ref()
                    .and_then(|params| params.audio())
                    .is_some()
            })
            .ok_or_else(|| "no audio track found".to_string())?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| "no audio codec parameters".to_string())?;
        let sample_rate = params.sample_rate;
        let channels = params.channels.as_ref().map(|value| value.count());
        let codec = format!("{:?}", params.codec);
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &Default::default())
            .map_err(|_| "no decoder for the probed audio codec".to_string())?;
        (track.id, sample_rate, channels, codec, decoder)
    };

    let mut packets = 0u64;
    let mut samples = 0u64;
    let mut prefix_truncated = false;
    loop {
        match format.next_packet() {
            Ok(Some(packet)) => {
                if packet.track_id != track_id {
                    continue;
                }
                let audio = decoder
                    .decode(&packet)
                    .map_err(|_| "Symphonia rejected a decrypted audio packet".to_string())?;
                let decoded = audio.samples_interleaved();
                if decoded == 0 {
                    continue;
                }
                packets += 1;
                samples += decoded as u64;
            }
            Ok(None) => break,
            Err(symphonia::core::errors::Error::IoError(error))
                if eof_policy == EofPolicy::AcceptTruncatedPrefix
                    && error.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                prefix_truncated = true;
                break;
            }
            Err(error) => return Err(format!("audio stream read error: {error}")),
        }
    }
    if samples == 0 {
        return Err("Symphonia decoded zero audio samples".to_string());
    }
    let duration_seconds = sample_rate
        .zip(channels)
        .filter(|(_, channel_count)| *channel_count > 0)
        .map(|(rate, channel_count)| samples as f64 / channel_count as f64 / f64::from(rate));

    Ok(DecodeSummary {
        packets,
        samples,
        sample_rate,
        channels,
        duration_seconds,
        codec,
        prefix_truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_buffer_never_prints_and_invalid_audio_fails() {
        let buffer = SecretBuffer::new(b"synthetic-audio-bytes".to_vec());
        assert_eq!(format!("{buffer:?}"), "[REDACTED audio bytes]");
        assert_eq!(buffer.len(), 21);
        assert_eq!(buffer.as_slice(), b"synthetic-audio-bytes");
        assert!(
            decode_in_memory(
                SecretBuffer::new(vec![0u8; 64]),
                "mp3",
                EofPolicy::RejectTruncated
            )
            .is_err()
        );
    }

    #[test]
    fn complete_fixture_decodes_strictly() {
        let full: &[u8] =
            include_bytes!("../../../crates/deezly-provider-local/tests/fixtures/dawn.flac");
        let summary = decode_in_memory(
            SecretBuffer::new(full.to_vec()),
            "flac",
            EofPolicy::RejectTruncated,
        )
        .expect("complete fixture decodes strictly");
        assert!(!summary.prefix_truncated);
        assert!(summary.packets > 0);
        assert!(summary.samples > 0);
    }

    #[test]
    fn truncated_prefix_eof_is_accepted_only_after_samples() {
        // Synthetic 440 Hz tone fixture generated for the local provider tests.
        let full: &[u8] =
            include_bytes!("../../../crates/deezly-provider-local/tests/fixtures/dawn.flac");
        let truncated = &full[..full.len() - 3];
        let accepted = decode_in_memory(
            SecretBuffer::new(truncated.to_vec()),
            "flac",
            EofPolicy::AcceptTruncatedPrefix,
        )
        .expect("truncated prefix accepted after decoded samples");
        assert!(accepted.prefix_truncated);
        assert!(accepted.packets > 0);
        assert!(accepted.samples > 0);

        let strict = decode_in_memory(
            SecretBuffer::new(truncated.to_vec()),
            "flac",
            EofPolicy::RejectTruncated,
        );
        assert!(strict.is_err());

        let header_only = &full[..42];
        assert!(
            decode_in_memory(
                SecretBuffer::new(header_only.to_vec()),
                "flac",
                EofPolicy::AcceptTruncatedPrefix,
            )
            .is_err()
        );
    }
}
