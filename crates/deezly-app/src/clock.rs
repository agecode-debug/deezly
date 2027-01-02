//! Injectable wall clock for cache maintenance timestamps.

use std::time::{SystemTime, UNIX_EPOCH};

/// Source of the current Unix time in seconds.
///
/// The cache cleanup policy and tests inject a clock so daily maintenance is
/// deterministic without touching the system clock.
pub trait Clock: Send + Sync {
    /// Returns the current Unix time in seconds, saturating at zero and
    /// `i64::MAX`.
    fn now_unix_seconds(&self) -> i64;
}

/// Production clock backed by the system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix_seconds(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            })
    }
}
