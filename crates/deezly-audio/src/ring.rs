//! Bounded lock-free sample ring sizing and generation tags (ADR 0003, ADR 0005).

use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

/// Maximum audio buffered in the ring: 2 s at the output rate and channel count.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) const RING_SECONDS: u64 = 2;

/// A decoded sample tagged with the playback generation that produced it.
///
/// Tagging samples lets the output callback discard audio from before a seek
/// without locking or draining the ring from another thread.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct RingSample {
    pub(crate) value: f32,
    pub(crate) generation: u32,
}

/// Ring capacity in interleaved samples for at most 2 s of output audio.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn ring_capacity_samples(sample_rate: u32, channels: u16) -> usize {
    let per_second = u128::from(sample_rate) * u128::from(channels);
    let capacity = per_second * u128::from(RING_SECONDS);
    usize::try_from(capacity).unwrap_or(usize::MAX)
}

/// Number of interleaved samples buffered before playback starts.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn threshold_samples(threshold: Duration, sample_rate: u32, channels: u16) -> usize {
    let nanos = threshold.as_nanos();
    let frames = nanos
        .saturating_mul(u128::from(sample_rate))
        .div_ceil(1_000_000_000);
    let samples = frames.saturating_mul(u128::from(channels));
    usize::try_from(samples).unwrap_or(usize::MAX)
}

/// Creates the producer/consumer pair for the playback ring.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) fn create_ring(capacity: usize) -> (Producer<RingSample>, Consumer<RingSample>) {
    RingBuffer::new(capacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_capacity_is_two_seconds_at_the_output_format() {
        assert_eq!(ring_capacity_samples(48_000, 2), 192_000);
        assert_eq!(ring_capacity_samples(44_100, 2), 176_400);
        assert_eq!(ring_capacity_samples(48_000, 1), 96_000);
        assert_eq!(ring_capacity_samples(192_000, 2), 768_000);
    }

    #[test]
    fn start_thresholds_match_local_and_network_values() {
        assert_eq!(
            threshold_samples(Duration::from_millis(250), 44_100, 2),
            22_050
        );
        assert_eq!(
            threshold_samples(Duration::from_millis(250), 48_000, 2),
            24_000
        );
        assert_eq!(threshold_samples(Duration::from_secs(1), 44_100, 2), 88_200);
        assert_eq!(threshold_samples(Duration::from_secs(1), 48_000, 2), 96_000);
        assert_eq!(threshold_samples(Duration::ZERO, 48_000, 2), 0);
    }

    #[test]
    fn thresholds_fit_in_the_two_second_ring() {
        for (rate, channels) in [(44_100, 1), (44_100, 2), (48_000, 2), (192_000, 2)] {
            let capacity = ring_capacity_samples(rate, channels);
            assert!(threshold_samples(Duration::from_secs(1), rate, channels) <= capacity);
            assert!(threshold_samples(Duration::from_millis(250), rate, channels) <= capacity);
        }
    }

    #[test]
    fn push_pop_and_backpressure_preserve_order_and_generations() {
        let (mut producer, mut consumer) = create_ring(8);
        assert_eq!(consumer.slots(), 0);
        for index in 0..8u32 {
            let sample = RingSample {
                value: index as f32,
                generation: 1,
            };
            assert!(producer.push(sample).is_ok());
        }
        assert_eq!(producer.slots(), 0);
        assert!(
            producer
                .push(RingSample {
                    value: 99.0,
                    generation: 1
                })
                .is_err()
        );
        assert_eq!(consumer.slots(), 8);

        let first = consumer.pop().expect("first sample");
        assert!((first.value - 0.0).abs() < f32::EPSILON);
        assert_eq!(producer.slots(), 1);
        assert!(
            producer
                .push(RingSample {
                    value: 8.0,
                    generation: 2
                })
                .is_ok()
        );

        let rest: Vec<RingSample> = std::iter::from_fn(|| consumer.pop().ok()).collect();
        assert_eq!(rest.len(), 8);
        assert!((rest[6].value - 7.0).abs() < f32::EPSILON);
        assert_eq!(rest[7].generation, 2);
        assert!(consumer.pop().is_err());
    }

    #[test]
    fn ring_slots_always_fit_a_complete_frame_when_enough_space_remains() {
        let channels = 2usize;
        let (mut producer, mut consumer) = create_ring(12);
        for frame in 0..6u32 {
            assert!(producer.slots() >= channels);
            for channel in 0..channels {
                let channel = u32::try_from(channel).expect("test channel index fits in u32");
                assert!(
                    producer
                        .push(RingSample {
                            value: (frame * 2 + channel) as f32,
                            generation: 7,
                        })
                        .is_ok()
                );
            }
        }
        assert!(producer.slots() < channels);
        let mut popped = 0;
        while let Ok(sample) = consumer.pop() {
            assert_eq!(sample.generation, 7);
            popped += 1;
        }
        assert_eq!(popped, 12);
        assert!(producer.slots() >= channels);
    }
}
