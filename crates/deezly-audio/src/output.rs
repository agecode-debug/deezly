//! Output backend abstraction and cpal implementation (ADR 0005).

use std::sync::mpsc::Sender;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::error::AudioError;

/// Chosen output stream format: sample rate and channel count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputConfig {
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Output channel count.
    pub channels: u16,
}

/// Source format asked of an output backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputRequest {
    /// Source sample rate in Hz.
    pub source_rate: u32,
    /// Source channel count.
    pub source_channels: u16,
}

/// Events reported asynchronously by an output backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputEvent {
    /// The default route changed and the backend rerouted the stream.
    DeviceChanged,
    /// The output device became unavailable.
    DeviceNotAvailable,
    /// The stream configuration was invalidated and must be rebuilt.
    StreamInvalidated,
    /// A buffer underrun or overrun occurred; counted, never fatal.
    Xrun,
    /// An unclassified output error that ends playback.
    Fatal(AudioError),
}

/// Render callback filled with interleaved `f32` samples by the output stream.
///
/// The callback must not allocate, lock, or log; it only reads the ring,
/// applies gain, and writes silence on underrun.
pub type RenderCallback = Box<dyn FnMut(&mut [f32]) + Send + 'static>;

/// Handle keeping an opened output stream alive; dropping it stops the stream.
pub trait OutputStream: 'static {}

/// Testable output backend abstraction wrapping cpal or a test double.
pub trait OutputBackend: Send {
    /// Chooses an output configuration for the source format.
    ///
    /// Backends prefer the source rate and channel count, then 48 kHz, then
    /// 44.1 kHz, and may map mono to stereo when the device has no mono format.
    fn select_config(&mut self, request: &OutputRequest) -> Result<OutputConfig, AudioError>;

    /// Opens and starts an output stream rendering through `render`.
    fn open_stream(
        &mut self,
        config: &OutputConfig,
        render: RenderCallback,
        events: Sender<OutputEvent>,
    ) -> Result<Box<dyn OutputStream>, AudioError>;
}

/// macOS default output backend built on cpal 0.18.2.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpalBackend;

impl CpalBackend {
    /// Creates a cpal backend using the default output device.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl OutputBackend for CpalBackend {
    fn select_config(&mut self, request: &OutputRequest) -> Result<OutputConfig, AudioError> {
        if request.source_rate == 0 || request.source_channels == 0 {
            return Err(AudioError::unavailable("invalid output request"));
        }
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::unavailable("no output device"))?;
        let ranges = device
            .supported_output_configs()
            .map_err(|error| AudioError::unavailable(format!("output configurations: {error}")))?;
        let specs: Vec<RangeSpec> = ranges
            .map(|range| RangeSpec {
                channels: range.channels(),
                min_rate: range.min_sample_rate(),
                max_rate: range.max_sample_rate(),
            })
            .collect();
        choose_config(&specs, *request).ok_or_else(|| {
            AudioError::unavailable(format!(
                "no supported output configuration for {} Hz / {} channels",
                request.source_rate, request.source_channels
            ))
        })
    }

    fn open_stream(
        &mut self,
        config: &OutputConfig,
        render: RenderCallback,
        events: Sender<OutputEvent>,
    ) -> Result<Box<dyn OutputStream>, AudioError> {
        if config.sample_rate == 0 || config.channels == 0 {
            return Err(AudioError::unavailable("invalid output configuration"));
        }
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::unavailable("no output device"))?;
        let selected = device
            .supported_output_configs()
            .map_err(|error| AudioError::unavailable(format!("output configurations: {error}")))?
            .filter(|range| {
                range.channels() == config.channels && range.contains_rate(config.sample_rate)
            })
            .min_by_key(|range| format_rank(range.sample_format()))
            .ok_or_else(|| {
                AudioError::unavailable(format!(
                    "output configuration {} Hz / {} channels is not supported",
                    config.sample_rate, config.channels
                ))
            })?;
        let supported = selected
            .try_with_sample_rate(config.sample_rate)
            .ok_or_else(|| AudioError::unavailable("output sample rate is not supported"))?;
        let stream_config = supported.config();
        let format = supported.sample_format();
        match format {
            SampleFormat::F32 => build_f32_stream(&device, &stream_config, render, events),
            SampleFormat::F64 => {
                build_converted_stream::<f64>(&device, &stream_config, render, events)
            }
            SampleFormat::I8 => {
                build_converted_stream::<i8>(&device, &stream_config, render, events)
            }
            SampleFormat::I16 => {
                build_converted_stream::<i16>(&device, &stream_config, render, events)
            }
            SampleFormat::I24 => {
                build_converted_stream::<cpal::I24>(&device, &stream_config, render, events)
            }
            SampleFormat::I32 => {
                build_converted_stream::<i32>(&device, &stream_config, render, events)
            }
            SampleFormat::I64 => {
                build_converted_stream::<i64>(&device, &stream_config, render, events)
            }
            SampleFormat::U8 => {
                build_converted_stream::<u8>(&device, &stream_config, render, events)
            }
            SampleFormat::U16 => {
                build_converted_stream::<u16>(&device, &stream_config, render, events)
            }
            SampleFormat::U32 => {
                build_converted_stream::<u32>(&device, &stream_config, render, events)
            }
            SampleFormat::U64 => {
                build_converted_stream::<u64>(&device, &stream_config, render, events)
            }
            SampleFormat::U24 => {
                build_converted_stream::<cpal::U24>(&device, &stream_config, render, events)
            }
            other => Err(AudioError::unavailable(format!(
                "output sample format {other} is not supported"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct RangeSpec {
    channels: u16,
    min_rate: u32,
    max_rate: u32,
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn choose_supported_config(
    supported: &[OutputConfig],
    request: OutputRequest,
) -> Option<OutputConfig> {
    let ranges: Vec<RangeSpec> = supported
        .iter()
        .map(|config| RangeSpec {
            channels: config.channels,
            min_rate: config.sample_rate,
            max_rate: config.sample_rate,
        })
        .collect();
    choose_config(&ranges, request)
}

fn choose_config(ranges: &[RangeSpec], request: OutputRequest) -> Option<OutputConfig> {
    let mut channel_candidates = Vec::with_capacity(2);
    channel_candidates.push(request.source_channels);
    if request.source_channels == 1 {
        channel_candidates.push(2);
    }
    let rate_candidates = [request.source_rate, 48_000, 44_100];
    for channels in channel_candidates {
        for rate in rate_candidates {
            if rate == 0 || channels == 0 {
                continue;
            }
            let supported = ranges.iter().any(|range| {
                range.channels == channels && range.min_rate <= rate && rate <= range.max_rate
            });
            if supported {
                return Some(OutputConfig {
                    sample_rate: rate,
                    channels,
                });
            }
        }
    }
    None
}

const fn format_rank(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::F32 => 0,
        SampleFormat::F64 => 1,
        SampleFormat::I32 => 2,
        SampleFormat::I24 => 3,
        SampleFormat::I16 => 4,
        SampleFormat::U32 => 5,
        SampleFormat::U24 => 6,
        SampleFormat::U16 => 7,
        _ => 8,
    }
}

fn map_cpal_event(error: &cpal::Error) -> OutputEvent {
    match error.kind() {
        cpal::ErrorKind::DeviceChanged => OutputEvent::DeviceChanged,
        cpal::ErrorKind::DeviceNotAvailable => OutputEvent::DeviceNotAvailable,
        cpal::ErrorKind::StreamInvalidated => OutputEvent::StreamInvalidated,
        cpal::ErrorKind::Xrun => OutputEvent::Xrun,
        kind => OutputEvent::Fatal(AudioError::unavailable(format!(
            "output stream error: {kind}"
        ))),
    }
}

fn map_open_error(error: &cpal::Error, config: OutputConfig) -> AudioError {
    AudioError::unavailable(format!(
        "cannot open output stream ({} Hz / {} channels): {error}",
        config.sample_rate, config.channels
    ))
}

struct CpalStream {
    _stream: cpal::Stream,
}

impl OutputStream for CpalStream {}

fn build_f32_stream(
    device: &Device,
    config: &StreamConfig,
    mut render: RenderCallback,
    events: Sender<OutputEvent>,
) -> Result<Box<dyn OutputStream>, AudioError> {
    let stream = device
        .build_output_stream::<f32, _, _>(
            *config,
            move |data: &mut [f32], _info| render(data),
            move |error| {
                let _ = events.send(map_cpal_event(&error));
            },
            None,
        )
        .map_err(|error| map_open_error(&error, output_config_from(config)))?;
    stream
        .play()
        .map_err(|error| map_open_error(&error, output_config_from(config)))?;
    Ok(Box::new(CpalStream { _stream: stream }))
}

fn build_converted_stream<T>(
    device: &Device,
    config: &StreamConfig,
    mut render: RenderCallback,
    events: Sender<OutputEvent>,
) -> Result<Box<dyn OutputStream>, AudioError>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    const SCRATCH_SAMPLES: usize = 1024;
    let channels = usize::from(config.channels).max(1);
    if channels > SCRATCH_SAMPLES {
        return Err(AudioError::unavailable("output channel count is too large"));
    }
    let chunk_samples = (SCRATCH_SAMPLES / channels) * channels;
    let stream = device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _info| {
                let mut scratch = [0.0_f32; SCRATCH_SAMPLES];
                for block in data.chunks_mut(chunk_samples) {
                    let f32_slice = &mut scratch[..block.len()];
                    render(f32_slice);
                    for (target, value) in block.iter_mut().zip(f32_slice.iter()) {
                        *target = T::from_sample(*value);
                    }
                }
            },
            move |error| {
                let _ = events.send(map_cpal_event(&error));
            },
            None,
        )
        .map_err(|error| map_open_error(&error, output_config_from(config)))?;
    stream
        .play()
        .map_err(|error| map_open_error(&error, output_config_from(config)))?;
    Ok(Box::new(CpalStream { _stream: stream }))
}

const fn output_config_from(config: &StreamConfig) -> OutputConfig {
    OutputConfig {
        sample_rate: config.sample_rate,
        channels: config.channels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(channels: u16, min_rate: u32, max_rate: u32) -> RangeSpec {
        RangeSpec {
            channels,
            min_rate,
            max_rate,
        }
    }

    #[test]
    fn config_selection_prefers_source_then_48k_then_44k1() {
        let ranges = [spec(2, 44_100, 192_000)];
        let chosen = choose_config(
            &ranges,
            OutputRequest {
                source_rate: 96_000,
                source_channels: 2,
            },
        )
        .expect("config");
        assert_eq!(
            chosen,
            OutputConfig {
                sample_rate: 96_000,
                channels: 2
            }
        );

        let only_48k = [spec(2, 48_000, 48_000)];
        let chosen = choose_config(
            &only_48k,
            OutputRequest {
                source_rate: 44_100,
                source_channels: 2,
            },
        )
        .expect("config");
        assert_eq!(
            chosen,
            OutputConfig {
                sample_rate: 48_000,
                channels: 2
            }
        );

        let only_44k = [spec(2, 44_100, 44_100)];
        let chosen = choose_config(
            &only_44k,
            OutputRequest {
                source_rate: 192_000,
                source_channels: 2,
            },
        )
        .expect("config");
        assert_eq!(
            chosen,
            OutputConfig {
                sample_rate: 44_100,
                channels: 2
            }
        );
    }

    #[test]
    fn config_selection_prefers_48k_over_44k1_when_source_is_rejected() {
        let ranges = [spec(2, 44_100, 44_100), spec(2, 48_000, 48_000)];
        let chosen = choose_config(
            &ranges,
            OutputRequest {
                source_rate: 192_000,
                source_channels: 2,
            },
        )
        .expect("config");
        assert_eq!(chosen.sample_rate, 48_000);
    }

    #[test]
    fn config_selection_maps_mono_to_stereo_when_needed() {
        let stereo_only = [spec(2, 44_100, 44_100)];
        let chosen = choose_config(
            &stereo_only,
            OutputRequest {
                source_rate: 44_100,
                source_channels: 1,
            },
        )
        .expect("config");
        assert_eq!(
            chosen,
            OutputConfig {
                sample_rate: 44_100,
                channels: 2
            }
        );
        let fallback = choose_config(
            &stereo_only,
            OutputRequest {
                source_rate: 96_000,
                source_channels: 2,
            },
        )
        .expect("falls back to the best supported rate");
        assert_eq!(
            fallback,
            OutputConfig {
                sample_rate: 44_100,
                channels: 2
            }
        );
        let incompatible = [spec(6, 44_100, 48_000)];
        assert!(
            choose_config(
                &incompatible,
                OutputRequest {
                    source_rate: 44_100,
                    source_channels: 2,
                }
            )
            .is_none()
        );
    }

    #[test]
    fn f32_is_preferred_over_other_sample_formats() {
        let formats = [
            SampleFormat::I16,
            SampleFormat::F32,
            SampleFormat::F64,
            SampleFormat::I32,
        ];
        let best = formats
            .into_iter()
            .min_by_key(|format| format_rank(*format))
            .expect("ranked");
        assert_eq!(best, SampleFormat::F32);
        assert!(format_rank(SampleFormat::F32) < format_rank(SampleFormat::F64));
    }

    #[test]
    fn cpal_stream_errors_map_to_defined_output_events() {
        let cases = [
            (cpal::ErrorKind::DeviceChanged, OutputEvent::DeviceChanged),
            (
                cpal::ErrorKind::DeviceNotAvailable,
                OutputEvent::DeviceNotAvailable,
            ),
            (
                cpal::ErrorKind::StreamInvalidated,
                OutputEvent::StreamInvalidated,
            ),
            (cpal::ErrorKind::Xrun, OutputEvent::Xrun),
        ];
        for (kind, expected) in cases {
            let event = map_cpal_event(&cpal::Error::new(kind));
            assert_eq!(event, expected);
        }
        let fatal = map_cpal_event(&cpal::Error::new(cpal::ErrorKind::PermissionDenied));
        assert!(
            matches!(fatal, OutputEvent::Fatal(_)),
            "expected fatal event, got {fatal:?}"
        );
        if let OutputEvent::Fatal(error) = fatal {
            assert_eq!(
                error.kind(),
                deezly_domain::error::ProviderErrorKind::Unavailable
            );
        }
    }
}
