//! Streaming resampling with rubato, used only when the output device rejects the source rate.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use crate::error::AudioError;

const CHUNK_FRAMES: usize = 1024;

/// Streaming FFT resampler with a fixed input chunk and trimmed startup delay.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct StreamResampler {
    inner: Fft<f32>,
    channels: usize,
    input_rate: u32,
    output_rate: u32,
    input_buffer: Vec<f32>,
    pending_frames: usize,
    output_buffer: Vec<f32>,
    delay_remaining: usize,
    total_input_frames: u64,
    kept_frames: u64,
}

impl StreamResampler {
    /// Creates a resampler from `input_rate` to `output_rate` for `channels` channels.
    pub(crate) fn new(
        input_rate: u32,
        output_rate: u32,
        channels: u16,
    ) -> Result<Self, AudioError> {
        let channels_usize = usize::from(channels);
        if input_rate == 0 || output_rate == 0 || channels_usize == 0 {
            return Err(AudioError::invalid_content(
                "invalid resampling configuration",
            ));
        }
        let input_rate_usize = usize::try_from(input_rate)
            .map_err(|_| AudioError::unsupported("sample rate is not representable"))?;
        let output_rate_usize = usize::try_from(output_rate)
            .map_err(|_| AudioError::unsupported("sample rate is not representable"))?;
        let inner = Fft::<f32>::new(
            input_rate_usize,
            output_rate_usize,
            CHUNK_FRAMES,
            channels_usize,
            FixedSync::Input,
        )
        .map_err(|error| AudioError::unsupported(format!("resampler setup: {error}")))?;
        let delay_remaining = inner.output_delay();
        let output_capacity = inner.output_frames_max();
        Ok(Self {
            inner,
            channels: channels_usize,
            input_rate,
            output_rate,
            input_buffer: vec![0.0; CHUNK_FRAMES * channels_usize],
            pending_frames: 0,
            output_buffer: vec![0.0; output_capacity * channels_usize],
            delay_remaining,
            total_input_frames: 0,
            kept_frames: 0,
        })
    }

    /// Resets the resampler state for a seek or stream rebuild.
    pub(crate) fn reset(&mut self) {
        self.inner.reset();
        self.pending_frames = 0;
        self.delay_remaining = self.inner.output_delay();
        self.total_input_frames = 0;
        self.kept_frames = 0;
    }

    /// Pushes interleaved `f32` frames and returns the resampled output available so far.
    pub(crate) fn push(&mut self, interleaved: &[f32]) -> Result<Vec<f32>, AudioError> {
        let channels = self.channels;
        if !interleaved.len().is_multiple_of(channels) {
            return Err(AudioError::invalid_content(
                "interleaved audio is not frame aligned",
            ));
        }
        let mut output = Vec::new();
        for frame in interleaved.chunks_exact(channels) {
            let start = self.pending_frames * channels;
            let end = start + channels;
            if let Some(destination) = self.input_buffer.get_mut(start..end) {
                destination.copy_from_slice(frame);
            }
            self.pending_frames += 1;
            self.total_input_frames = self.total_input_frames.saturating_add(1);
            if self.pending_frames == CHUNK_FRAMES {
                self.pending_frames = 0;
                self.process(None, &mut output)?;
            }
        }
        Ok(output)
    }

    /// Flushes buffered frames and resampler delay at end of stream.
    pub(crate) fn flush(&mut self) -> Result<Vec<f32>, AudioError> {
        let expected_frames = self.expected_frames();
        let mut output = Vec::new();
        if self.pending_frames > 0 {
            let remaining = self.pending_frames;
            self.pending_frames = 0;
            self.process(Some(remaining), &mut output)?;
        }
        let mut pumps = 0usize;
        let chunk_frames = u64::try_from(CHUNK_FRAMES).unwrap_or(1);
        let max_pumps = 16 + usize::try_from(expected_frames / chunk_frames).unwrap_or(usize::MAX);
        while self.kept_frames < expected_frames {
            self.process(Some(0), &mut output)?;
            pumps += 1;
            if pumps > max_pumps {
                break;
            }
        }
        if self.kept_frames > expected_frames {
            let excess_frames = self.kept_frames - expected_frames;
            let excess_frames = usize::try_from(excess_frames).unwrap_or(usize::MAX);
            let excess_samples = excess_frames.saturating_mul(self.channels);
            let keep_len = output.len().saturating_sub(excess_samples);
            output.truncate(keep_len);
            self.kept_frames = expected_frames;
        }
        Ok(output)
    }

    fn expected_frames(&self) -> u64 {
        let input = u128::from(self.total_input_frames);
        let numerator = input * u128::from(self.output_rate) + u128::from(self.input_rate) / 2;
        let frames = numerator / u128::from(self.input_rate);
        u64::try_from(frames).unwrap_or(u64::MAX)
    }

    fn process(
        &mut self,
        partial_len: Option<usize>,
        output: &mut Vec<f32>,
    ) -> Result<(), AudioError> {
        let channels = self.channels;
        let output_capacity = self.inner.output_frames_max();
        let input_adapter = InterleavedSlice::new(&self.input_buffer, channels, CHUNK_FRAMES)
            .map_err(|error| AudioError::invalid_content(format!("resampler input: {error}")))?;
        let mut output_adapter =
            InterleavedSlice::new_mut(&mut self.output_buffer, channels, output_capacity).map_err(
                |error| AudioError::invalid_content(format!("resampler output: {error}")),
            )?;
        let indexing = partial_len.map(|frames| Indexing {
            partial_len: Some(frames),
            ..Indexing::default()
        });
        let (_, produced_frames) = self
            .inner
            .process_into_buffer(&input_adapter, &mut output_adapter, indexing.as_ref())
            .map_err(|error| AudioError::unavailable(format!("resampler failed: {error}")))?;
        let first_kept = if self.delay_remaining > 0 {
            let drop = self.delay_remaining.min(produced_frames);
            self.delay_remaining -= drop;
            drop
        } else {
            0usize
        };
        for frame in first_kept..produced_frames {
            let start = frame * channels;
            let end = start + channels;
            if let Some(samples) = self.output_buffer.get(start..end) {
                output.extend_from_slice(samples);
            }
        }
        let kept = produced_frames.saturating_sub(first_kept);
        self.kept_frames = self.kept_frames.saturating_add(kept as u64);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frames: usize, channels: usize) -> Vec<f32> {
        let mut samples = vec![0.0f32; frames * channels];
        for frame in 0..frames {
            let phase = (frame as f32) * 440.0 * 2.0 * std::f32::consts::PI / (rate as f32);
            let value = phase.sin() * 0.5;
            for channel in 0..channels {
                samples[frame * channels + channel] = value;
            }
        }
        samples
    }

    fn rms(samples: &[f32]) -> f32 {
        let sum: f32 = samples.iter().map(|value| value * value).sum();
        (sum / samples.len().max(1) as f32).sqrt()
    }

    #[test]
    fn resamples_44k1_to_48k_with_expected_length_and_tone_energy() {
        let input = tone(44_100, 22_050, 2);
        let mut resampler = StreamResampler::new(44_100, 48_000, 2).expect("resampler");
        let mut output = Vec::new();
        for chunk in input.chunks(2000 * 2) {
            output.extend(resampler.push(chunk).expect("push"));
        }
        output.extend(resampler.flush().expect("flush"));
        let frames = output.len() / 2;
        assert!((23_995..=24_005).contains(&frames), "frames={frames}");
        let middle = &output[10_000..10_000 + 4800 * 2];
        assert!(rms(middle) > 0.2, "resampled tone keeps energy");
        let tail = &output[(frames - 2400) * 2..];
        assert!(rms(tail) > 0.2, "resampled tone keeps the tail");
        let first = &output[0..2400 * 2];
        assert!(rms(first) > 0.15, "startup delay is trimmed");
    }

    #[test]
    fn resamples_192k_to_48k_for_hi_res_sources() {
        let input = tone(192_000, 96_000, 2);
        let mut resampler = StreamResampler::new(192_000, 48_000, 2).expect("resampler");
        let mut output = Vec::new();
        for chunk in input.chunks(4096 * 2) {
            output.extend(resampler.push(chunk).expect("push"));
        }
        output.extend(resampler.flush().expect("flush"));
        let frames = output.len() / 2;
        assert!((23_990..=24_010).contains(&frames), "frames={frames}");
        assert!(rms(&output[10_000..10_000 + 4800 * 2]) > 0.2);
    }

    #[test]
    fn resamples_44k1_to_192k_when_the_device_needs_a_higher_rate() {
        let input = tone(44_100, 22_050, 2);
        let mut resampler = StreamResampler::new(44_100, 192_000, 2).expect("resampler");
        let output = {
            let mut out = resampler.push(&input).expect("push");
            out.extend(resampler.flush().expect("flush"));
            out
        };
        let frames = output.len() / 2;
        assert!((95_990..=96_010).contains(&frames), "frames={frames}");
        assert!(rms(&output[40_000..40_000 + 9600 * 2]) > 0.2);
    }

    #[test]
    fn reset_clears_state_between_seek_generations() {
        let input = tone(44_100, 22_050, 2);
        let mut resampler = StreamResampler::new(44_100, 48_000, 2).expect("resampler");
        let _ = resampler.push(&input).expect("push");
        let _ = resampler.flush().expect("flush");
        resampler.reset();
        let short = tone(44_100, 4_410, 1);
        let mut mono = StreamResampler::new(44_100, 48_000, 1).expect("mono resampler");
        let mut first = mono.push(&short).expect("mono push");
        first.extend(mono.flush().expect("mono flush"));
        assert!((4_795..=4_805).contains(&(first.len())));
        resampler.reset();
        let second = {
            let mut out = resampler.push(&tone(44_100, 4_410, 2)).expect("push");
            out.extend(resampler.flush().expect("flush"));
            out
        };
        assert!((4_795..=4_805).contains(&(second.len() / 2)));
    }

    #[test]
    fn invalid_configuration_and_misaligned_input_return_typed_errors() {
        assert!(matches!(
            StreamResampler::new(0, 48_000, 2),
            Err(AudioError::InvalidContent { .. })
        ));
        let mut resampler = StreamResampler::new(44_100, 48_000, 2).expect("resampler");
        let error = resampler.push(&[1.0, 2.0, 3.0]).expect_err("misaligned");
        assert!(matches!(error, AudioError::InvalidContent { .. }));
    }
}
