//! NFR-003 measurement instrumentation behind `DEEZLY_MEASURE=1`.
//!
//! The module is the single owner of the measurement sink: JSON lines go to
//! stderr and to `logs/measure.log` only when the environment variable equals
//! `1`. Without it, no event is written, no file is created, and no timestamp
//! is read for measurement.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

/// Environment variable enabling measurement output when set to `1`.
pub const MEASURE_ENV: &str = "DEEZLY_MEASURE";
/// Measurement log file name inside the logs directory.
pub const MEASURE_FILE_NAME: &str = "measure.log";

/// Reports whether an environment value enables measurement.
///
/// Only the exact value `1` enables it; every other value keeps measurement
/// off and nothing is recorded.
#[must_use]
pub fn measurement_enabled(value: Option<&str>) -> bool {
    matches!(value, Some("1"))
}

/// Frame statistics reported by the UI every 10 seconds while measuring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStats {
    /// Number of frames presented in the reporting window.
    pub frames: u64,
    /// Median frame interval in microseconds.
    pub interval_p50_us: u64,
    /// 95th percentile frame interval in microseconds.
    pub interval_p95_us: u64,
    /// 99th percentile frame interval in microseconds.
    pub interval_p99_us: u64,
    /// Median application work per frame in microseconds.
    pub app_work_p50_us: u64,
    /// 95th percentile application work per frame in microseconds.
    pub app_work_p95_us: u64,
    /// Monitor refresh rate reported by the viewport, when known.
    pub refresh_hz: Option<u32>,
}

struct Sink {
    origin: Option<Instant>,
    file_path: PathBuf,
    stderr: Arc<Mutex<Box<dyn Write + Send>>>,
}

/// Single-owner measurement sink.
pub struct Measurement {
    sink: Option<Sink>,
}

impl fmt::Debug for Measurement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Measurement")
            .field("enabled", &self.is_enabled())
            .finish_non_exhaustive()
    }
}

impl Measurement {
    /// Creates a measurement sink from the `DEEZLY_MEASURE` environment
    /// variable. When disabled, no file or directory is created.
    #[must_use]
    pub fn from_env(log_directory: &Path) -> Self {
        let enabled = measurement_enabled(std::env::var(MEASURE_ENV).ok().as_deref());
        Self::new(enabled, log_directory)
    }

    /// Creates a measurement sink writing stderr and `log_directory/measure.log`
    /// when enabled.
    #[must_use]
    pub fn new(enabled: bool, log_directory: &Path) -> Self {
        Self::with_writer(enabled, log_directory, Box::new(io::stderr()))
    }

    /// Creates a measurement sink with an injected stderr writer (tests).
    #[must_use]
    pub fn with_writer(enabled: bool, log_directory: &Path, stderr: Box<dyn Write + Send>) -> Self {
        let sink = enabled.then(|| Sink {
            origin: None,
            file_path: log_directory.join(MEASURE_FILE_NAME),
            stderr: Arc::new(Mutex::new(stderr)),
        });
        Self { sink }
    }

    /// Creates a disabled sink that emits and records nothing.
    #[must_use]
    pub const fn disabled() -> Self {
        Self { sink: None }
    }

    /// Returns whether measurement is enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.sink.is_some()
    }

    /// Records the `start` event and opens the monotonic clock origin.
    pub fn start(&mut self) {
        if let Some(sink) = self.sink.as_mut() {
            sink.origin = Some(Instant::now());
            self.emit(&json!({"event": "start"}));
        }
    }

    /// Records the `ready` event.
    pub fn ready(&mut self) {
        if self.sink.is_some() {
            let elapsed_ms = self.elapsed_ms();
            self.emit(&json!({"event": "ready", "elapsed_ms": elapsed_ms}));
        }
    }

    /// Records the `first_frame` event.
    pub fn first_frame(&mut self) {
        if self.sink.is_some() {
            let elapsed_ms = self.elapsed_ms();
            self.emit(&json!({"event": "first_frame", "elapsed_ms": elapsed_ms}));
        }
    }

    /// Records the `first_sound` event.
    pub fn first_sound(
        &mut self,
        source: &str,
        format: &str,
        duration_ms_since_command: u64,
        start_threshold_ms: u64,
    ) {
        if self.sink.is_some() {
            self.emit(&json!({
                "event": "first_sound",
                "source": source,
                "format": format,
                "duration_ms_since_command": duration_ms_since_command,
                "start_threshold_ms": start_threshold_ms,
            }));
        }
    }

    /// Records the `track_started` event.
    pub fn track_started(&mut self, source: &str, track_id: &str) {
        if self.sink.is_some() {
            self.emit(&json!({
                "event": "track_started",
                "source": source,
                "track_id": track_id,
            }));
        }
    }

    /// Records the `track_ended` event.
    pub fn track_ended(&mut self, source: &str, track_id: &str) {
        if self.sink.is_some() {
            self.emit(&json!({
                "event": "track_ended",
                "source": source,
                "track_id": track_id,
            }));
        }
    }

    /// Records the `frame_stats` event.
    pub fn frame_stats(&mut self, stats: &FrameStats) {
        if self.sink.is_some() {
            let mut value = json!({
                "event": "frame_stats",
                "frames": stats.frames,
                "interval_p50_us": stats.interval_p50_us,
                "interval_p95_us": stats.interval_p95_us,
                "interval_p99_us": stats.interval_p99_us,
                "app_work_p50_us": stats.app_work_p50_us,
                "app_work_p95_us": stats.app_work_p95_us,
            });
            if let Some(refresh_hz) = stats.refresh_hz
                && let Some(object) = value.as_object_mut()
            {
                object.insert("refresh_hz".to_owned(), Value::from(refresh_hz));
            }
            self.emit(&value);
        }
    }

    fn elapsed_ms(&self) -> u64 {
        self.sink
            .as_ref()
            .and_then(|sink| sink.origin)
            .map_or(0, |origin| {
                u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX)
            })
    }

    fn emit(&self, value: &Value) {
        let Some(sink) = self.sink.as_ref() else {
            return;
        };
        let Ok(serialized) = serde_json::to_string(value) else {
            return;
        };
        let line = format!("{serialized}\n");
        if let Ok(mut stderr) = sink.stderr.lock() {
            let _ = stderr.write_all(line.as_bytes());
            let _ = stderr.flush();
        }
        if let Some(parent) = sink.file_path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&sink.file_path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl Buffer {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn events(text: &str) -> Vec<Value> {
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn only_the_exact_value_one_enables_measurement() {
        assert!(measurement_enabled(Some("1")));
        for value in [None, Some("0"), Some("true"), Some(""), Some(" 1 ")] {
            assert!(!measurement_enabled(value), "{value:?}");
        }
    }

    #[test]
    fn disabled_measurement_emits_nothing_and_creates_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let capture = Buffer::default();
        let mut measurement = Measurement::with_writer(false, &logs, Box::new(capture.clone()));
        measurement.start();
        measurement.ready();
        measurement.first_frame();
        measurement.first_sound("local", "wav", 10, 250);
        measurement.track_started("local", "t1");
        measurement.track_ended("local", "t1");
        measurement.frame_stats(&FrameStats {
            frames: 1,
            interval_p50_us: 1,
            interval_p95_us: 1,
            interval_p99_us: 1,
            app_work_p50_us: 1,
            app_work_p95_us: 1,
            refresh_hz: Some(60),
        });
        assert_eq!(capture.text(), "");
        assert!(!logs.exists());
        assert!(!logs.join(MEASURE_FILE_NAME).exists());
    }

    #[tokio::test]
    async fn enabled_measurement_writes_json_lines_to_stderr_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let capture = Buffer::default();
        let mut measurement = Measurement::with_writer(true, &logs, Box::new(capture.clone()));
        measurement.start();
        measurement.ready();
        measurement.first_frame();
        measurement.first_sound("deezer", "flac 44100Hz 2ch", 42, 1000);
        measurement.track_started("deezer", "track-1");
        measurement.frame_stats(&FrameStats {
            frames: 600,
            interval_p50_us: 16_600,
            interval_p95_us: 16_900,
            interval_p99_us: 17_200,
            app_work_p50_us: 1_500,
            app_work_p95_us: 2_800,
            refresh_hz: Some(60),
        });
        measurement.track_ended("deezer", "track-1");
        let stderr_text = capture.text();
        let file_text = std::fs::read_to_string(logs.join(MEASURE_FILE_NAME)).unwrap();
        assert_eq!(stderr_text, file_text);
        let parsed = events(&stderr_text);
        let names: Vec<&str> = parsed
            .iter()
            .map(|event| event["event"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "start",
                "ready",
                "first_frame",
                "first_sound",
                "track_started",
                "frame_stats",
                "track_ended"
            ]
        );
        let first_sound = &parsed[3];
        assert_eq!(first_sound["source"], "deezer");
        assert_eq!(first_sound["duration_ms_since_command"], 42);
        assert_eq!(first_sound["start_threshold_ms"], 1000);
        let stats = &parsed[5];
        assert_eq!(stats["frames"], 600);
        assert_eq!(stats["interval_p95_us"], 16_900);
        assert_eq!(stats["refresh_hz"], 60);
    }
}
