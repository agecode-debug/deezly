//! Software gain stage with smooth ramps (ADR 0005: 15 ms ramps, no clicks).

use std::time::Duration;

/// Default gain ramp duration used by the playback pipeline.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) const DEFAULT_RAMP_MS: u64 = 15;

/// Linear per-frame gain ramp towards a target in `0.0..=1.0`.
#[derive(Debug, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_frames: u32,
}

impl GainRamp {
    /// Creates a silent ramp for the given sample rate and ramp duration.
    pub(crate) fn new(sample_rate: u32, ramp_duration: Duration) -> Self {
        let ramp_frames = duration_to_frames(ramp_duration, sample_rate);
        Self {
            current: 0.0,
            target: 0.0,
            step: 0.0,
            remaining: 0,
            ramp_frames,
        }
    }

    /// Sets the target gain, starting a new ramp from the current gain when it changes.
    pub(crate) fn set_target(&mut self, target: f32) {
        let target = if target.is_finite() {
            target.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (target - self.target).abs() > f32::EPSILON {
            self.target = target;
            self.begin_ramp();
        }
    }

    /// Resets the current gain to zero and ramps to the current target (seek, resume, underrun).
    pub(crate) fn reset_and_ramp(&mut self) {
        self.current = 0.0;
        self.begin_ramp();
    }

    fn begin_ramp(&mut self) {
        if self.ramp_frames == 0 {
            self.current = self.target;
            self.remaining = 0;
            self.step = 0.0;
        } else {
            self.remaining = self.ramp_frames;
            self.step = (self.target - self.current) / self.ramp_frames as f32;
        }
    }

    /// Advances one frame and returns the gain to apply to that frame.
    pub(crate) fn next_gain(&mut self) -> f32 {
        if self.remaining == 0 {
            self.current = self.target;
            return self.current;
        }
        self.remaining -= 1;
        if self.remaining == 0 {
            self.current = self.target;
        } else {
            self.current += self.step;
        }
        self.current
    }

    /// Returns true when the ramp has reached silence (target and current gain are zero).
    pub(crate) const fn is_silent(&self) -> bool {
        self.target == 0.0 && self.current == 0.0
    }

    /// Current gain value.
    #[cfg(test)]
    pub(crate) const fn current(&self) -> f32 {
        self.current
    }

    /// Jumps to the target gain, for tests that do not exercise the ramp.
    #[cfg(test)]
    pub(crate) const fn snap_to_target(&mut self) {
        self.current = self.target;
        self.remaining = 0;
        self.step = 0.0;
    }
}

fn duration_to_frames(duration: Duration, sample_rate: u32) -> u32 {
    let nanos = duration.as_nanos().saturating_mul(u128::from(sample_rate));
    let frames = nanos.div_ceil(1_000_000_000);
    u32::try_from(frames).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifteen_millisecond_ramp_is_continuous_and_reaches_the_target() {
        let mut ramp = GainRamp::new(44_100, Duration::from_millis(DEFAULT_RAMP_MS));
        let expected_frames = 662;
        ramp.set_target(1.0);
        let mut previous = ramp.current();
        let mut max_step = 0.0_f32;
        let mut values = Vec::new();
        for _ in 0..expected_frames {
            let value = ramp.next_gain();
            max_step = max_step.max((value - previous).abs());
            previous = value;
            values.push(value);
        }
        assert!(values[0] > 0.0);
        assert!(values[0] < 0.01);
        assert!((ramp.current() - 1.0).abs() < f32::EPSILON);
        assert!(max_step <= 1.0 / expected_frames as f32 + 1e-5);
        assert!((ramp.next_gain() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn target_changes_ramp_from_the_current_gain_without_a_jump() {
        let mut ramp = GainRamp::new(48_000, Duration::from_millis(DEFAULT_RAMP_MS));
        ramp.set_target(1.0);
        for _ in 0..720 {
            ramp.next_gain();
        }
        let before = ramp.current();
        ramp.set_target(0.25);
        let first = ramp.next_gain();
        assert!((first - before).abs() <= 0.75 / 720.0 + 1e-5);
        for _ in 0..720 {
            ramp.next_gain();
        }
        assert!((ramp.current() - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn reset_ramps_from_zero_and_targets_are_clamped() {
        let mut ramp = GainRamp::new(44_100, Duration::from_millis(DEFAULT_RAMP_MS));
        ramp.set_target(4.0);
        for _ in 0..662 {
            ramp.next_gain();
        }
        assert!((ramp.current() - 1.0).abs() < f32::EPSILON);
        ramp.reset_and_ramp();
        let first = ramp.next_gain();
        assert!(first > 0.0 && first < 0.01);
        ramp.set_target(-2.0);
        let mut silent = GainRamp::new(48_000, Duration::ZERO);
        silent.set_target(0.5);
        assert!((silent.next_gain() - 0.5).abs() < f32::EPSILON);
        silent.set_target(f32::NAN);
        assert!(silent.next_gain().abs() < f32::EPSILON);
        assert!(silent.is_silent());
    }
}
