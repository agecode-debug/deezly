//! Symphonia probing and decoding to interleaved `f32` (ADR 0005).

use std::time::Duration;

use symphonia::core::audio::Channels;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{
    MediaSource as SymphoniaMediaSource, MediaSourceStream, MediaSourceStreamOptions,
};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use crate::error::{AudioError, map_symphonia_error};
use crate::source::MediaSource;

/// Format information reported by probing a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInfo {
    /// Source sample rate in Hz.
    pub sample_rate: u32,
    /// Source channel count.
    pub channels: u16,
    /// Bits per decoded sample when known (for example 16 or 24 for FLAC).
    pub bits_per_sample: Option<u32>,
    /// Container short name reported by Symphonia (for example `flac`, `mp3`, `isomp4`).
    pub container: String,
    /// Track duration when the container reports it.
    pub duration: Option<Duration>,
    /// Whether the underlying source supports ranged reads and seeks.
    pub seekable: bool,
}

/// Interleaved `f32` audio decoded from one packet.
#[derive(Debug)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct DecodedChunk {
    pub(crate) samples: Vec<f32>,
}

/// Probed stream with an open Symphonia format reader and decoder.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct Probed {
    pub(crate) info: AudioInfo,
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
}

impl Probed {
    /// Decodes the next audio packet, or returns `None` at end of stream.
    pub(crate) fn next_chunk(&mut self) -> Result<Option<DecodedChunk>, AudioError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(error) => return Err(map_symphonia_error("demux", error)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = self
                .decoder
                .decode(&packet)
                .map_err(|error| map_symphonia_error("decode", error))?;
            let frames = decoded.frames();
            let channels = decoded.num_planes();
            if frames == 0 || channels == 0 {
                continue;
            }
            if decoded.spec().rate() != self.info.sample_rate
                || channels != usize::from(self.info.channels)
            {
                return Err(AudioError::invalid_content(
                    "decoded audio parameters changed mid-stream",
                ));
            }
            let mut samples = vec![0.0f32; frames * channels];
            decoded.copy_to_slice_interleaved(&mut samples[..]);
            return Ok(Some(DecodedChunk { samples }));
        }
    }

    /// Seeks accurately to `target`, then resets the decoder for the discontinuity.
    pub(crate) fn seek(&mut self, target: Duration) -> Result<(), AudioError> {
        if !self.info.seekable {
            return Err(AudioError::unsupported("stream is not seekable"));
        }
        let millis = i64::try_from(target.as_millis()).unwrap_or(i64::MAX);
        let time = Time::from_millis(millis);
        self.reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|error| map_symphonia_error("seek", error))?;
        self.decoder.reset();
        Ok(())
    }
}

/// Probes `media` and opens the default audio track decoder.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn open(media: MediaSource) -> Result<Probed, AudioError> {
    let seekable = SymphoniaMediaSource::is_seekable(&media);
    let stream = MediaSourceStream::new(Box::new(media), MediaSourceStreamOptions::default());
    let reader = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| map_symphonia_error("probe", error))?;
    let container = reader.format_info().short_name.to_owned();
    let (track_id, params, time_base, track_duration, num_frames) = {
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::invalid_content("stream has no audio track"))?;
        let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
            return Err(AudioError::invalid_content(
                "audio track has no codec parameters",
            ));
        };
        (
            track.id,
            params.clone(),
            track.time_base,
            track.duration,
            track.num_frames,
        )
    };
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|error| map_symphonia_error("decoder", error))?;
    let decoder_params = decoder.codec_params();
    let sample_rate = params
        .sample_rate
        .or(decoder_params.sample_rate)
        .ok_or_else(|| AudioError::invalid_content("audio stream has no sample rate"))?;
    if sample_rate == 0 {
        return Err(AudioError::invalid_content("audio sample rate is zero"));
    }
    let channels_source = params
        .channels
        .as_ref()
        .or(decoder_params.channels.as_ref())
        .map_or(0, Channels::count);
    let channels = u16::try_from(channels_source)
        .map_err(|_| AudioError::unsupported("audio stream has too many channels"))?;
    if channels == 0 {
        return Err(AudioError::invalid_content("audio stream has no channels"));
    }
    let bits_per_sample = params.bits_per_sample.or(decoder_params.bits_per_sample);
    let duration = duration_from_track(track_duration, time_base, num_frames, sample_rate);
    let info = AudioInfo {
        sample_rate,
        channels,
        bits_per_sample,
        container,
        duration,
        seekable,
    };
    Ok(Probed {
        info,
        reader,
        decoder,
        track_id,
    })
}

fn duration_from_track(
    track_duration: Option<symphonia::core::units::Duration>,
    time_base: Option<symphonia::core::units::TimeBase>,
    num_frames: Option<u64>,
    sample_rate: u32,
) -> Option<Duration> {
    if let (Some(duration), Some(time_base)) = (track_duration, time_base)
        && let Some(time) = time_base.calc_duration(duration)
    {
        let millis = time.as_millis();
        if let Ok(millis) = u64::try_from(millis) {
            return Some(Duration::from_millis(millis));
        }
    }
    let frames = num_frames?;
    let millis = u128::from(frames)
        .checked_mul(1_000)?
        .checked_div(u128::from(sample_rate))?;
    u64::try_from(millis).ok().map(Duration::from_millis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{MemoryRangeSource, fixture_bytes};

    fn open_fixture(name: &str) -> Probed {
        let bytes = fixture_bytes(name);
        let media = MediaSource::new(Box::new(MemoryRangeSource::new(bytes)));
        open(media).expect("fixture probes")
    }

    fn decode_all(probed: &mut Probed) -> Vec<f32> {
        let mut samples = Vec::new();
        while let Some(chunk) = probed.next_chunk().expect("decode chunk") {
            samples.extend_from_slice(&chunk.samples);
        }
        samples
    }

    fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = samples.iter().map(|value| value * value).sum();
        (sum / samples.len() as f32).sqrt()
    }

    #[test]
    fn decodes_the_supported_format_matrix_to_non_silent_f32() {
        let fixtures = [
            ("tone-flac16.flac", 44_100u32, 16u32),
            ("tone-flac24-192.flac", 192_000, 24),
            ("tone.mp3", 44_100, 0),
            ("tone-aac.m4a", 44_100, 0),
            ("tone-alac.m4a", 44_100, 0),
            ("tone-vorbis.ogg", 44_100, 0),
            ("tone.wav", 44_100, 16),
        ];
        for (name, rate, bits) in fixtures {
            let mut probed = open_fixture(name);
            let info = probed.info.clone();
            assert_eq!(info.sample_rate, rate, "{name} sample rate");
            assert_eq!(info.channels, 2, "{name} channels");
            assert!(info.seekable, "{name} seekable");
            if bits > 0 {
                assert_eq!(info.bits_per_sample, Some(bits), "{name} bits");
            }
            let duration = info.duration.expect("fixture duration is reported");
            assert!(
                duration >= Duration::from_millis(430) && duration <= Duration::from_millis(650),
                "{name} duration={duration:?}"
            );
            let samples = decode_all(&mut probed);
            let frames = samples.len() / 2;
            let expected = u64::from(rate) / 2;
            let tolerance = u64::from(rate) / 20;
            assert!(
                (frames as u64).abs_diff(expected) <= tolerance,
                "{name} frames={frames} expected≈{expected}"
            );
            let middle_index = samples.len() / 2;
            let middle = &samples[middle_index.saturating_sub(2_000)..middle_index + 2_000];
            assert!(rms(middle) > 0.1, "{name} decoded tone is non-silent");
            assert!(samples.iter().all(|value| value.is_finite()));
            assert!(samples.iter().all(|value| value.abs() <= 1.0));
        }
    }

    #[test]
    fn probed_info_reports_container_and_unsupported_content_errors() {
        let probed = open_fixture("tone-flac16.flac");
        assert_eq!(probed.info.container, "flac");
        let probed_aac = open_fixture("tone-aac.m4a");
        assert_eq!(probed_aac.info.container, "isomp4");
        let probed_wav = open_fixture("tone.wav");
        assert_eq!(probed_wav.info.container, "wave");

        let text = b"this is not an audio container at all".to_vec();
        let media = MediaSource::new(Box::new(MemoryRangeSource::new(text)));
        let error = open(media).err().expect("text must not probe as audio");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );

        let mut truncated = fixture_bytes("tone-flac16.flac");
        let keep = truncated.len() / 3;
        truncated.truncate(keep);
        let media = MediaSource::new(Box::new(MemoryRangeSource::new(truncated)));
        let outcome = open(media).and_then(|mut probed| {
            while probed.next_chunk()?.is_some() {}
            Ok(())
        });
        let error = outcome.expect_err("truncated FLAC must fail clearly");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[test]
    fn corrupted_metadata_fails_with_invalid_content() {
        let mut bytes = fixture_bytes("tone-flac16.flac");
        // Flip one bit of the STREAMINFO sample rate: the frames still decode at
        // 44.1 kHz, so the decoder must reject the inconsistent stream.
        bytes[18] ^= 0x01;
        let media = MediaSource::new(Box::new(MemoryRangeSource::new(bytes)));
        let outcome = open(media).and_then(|mut probed| {
            while probed.next_chunk()?.is_some() {}
            Ok(())
        });
        let error = outcome.expect_err("inconsistent STREAMINFO must fail clearly");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[test]
    fn non_seekable_stream_probes_with_seekable_false_and_decodes() {
        let bytes = fixture_bytes("tone.wav");
        let media = MediaSource::new(Box::new(MemoryRangeSource::non_seekable(bytes)));
        let mut probed = open(media).expect("non-seekable WAV probes");
        assert!(!probed.info.seekable);
        let samples = decode_all(&mut probed);
        assert!(samples.len() > 40_000);
    }

    #[test]
    fn accurate_seek_lands_near_the_target_and_decodes_the_tail() {
        for name in ["tone.wav", "tone-flac16.flac", "tone.mp3"] {
            let mut probed = open_fixture(name);
            let full = decode_all(&mut probed);
            let full_frames = full.len() / 2;
            assert!(
                (18_000..=26_000).contains(&full_frames),
                "{name} full frames={full_frames}"
            );
            probed.seek(Duration::from_millis(250)).expect("seek");
            let tail = decode_all(&mut probed);
            let tail_frames = tail.len() / 2;
            assert!(
                tail_frames > 5_000 && tail_frames < 15_000,
                "{name} tail_frames={tail_frames} (full frames={})",
                full.len() / 2
            );
            assert!(rms(&tail) > 0.05, "{name} tail is audible");
        }
        let mut probed = open_fixture("tone.wav");
        probed
            .seek(Duration::from_millis(250))
            .expect("second seek");
        let again = decode_all(&mut probed);
        assert!(again.len() / 2 > 5_000);
    }

    #[test]
    fn non_seekable_stream_refuses_seek() {
        let bytes = fixture_bytes("tone.wav");
        let media = MediaSource::new(Box::new(MemoryRangeSource::non_seekable(bytes)));
        let mut probed = open(media).expect("probes");
        let error = probed
            .seek(Duration::from_millis(100))
            .expect_err("seek refused");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unsupported
        );
    }
}
