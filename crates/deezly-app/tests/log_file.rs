//! Local log file rotation, panic hook and default directory tests
//! (ADR 0010, NFR-011).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "integration tests exercise a real rotating writer and intentionally panic to test the hook"
)]

mod support;

use std::fs;
use std::panic::{self, AssertUnwindSafe};

use deezly_app::logfile::{
    LOG_BACKUP_NAME, LOG_FILE_MAX_BYTES, LOG_FILE_NAME, RotatingLog, default_log_directory,
    install_panic_hook,
};
use deezly_store::SqliteStore;
use support::SharedCapture;
use tracing_subscriber::prelude::*;

fn line_indices(text: &str) -> Vec<u32> {
    text.match_indices("line ")
        .filter_map(|(index, _)| {
            text.get(index + 5..index + 10)
                .and_then(|digits| digits.parse::<u32>().ok())
        })
        .collect()
}

#[test]
fn rotating_log_caps_two_files_and_keeps_newest_lines() {
    let directory = tempfile::tempdir().unwrap();
    let logs = directory.path().join("logs");
    let log = RotatingLog::new(&logs).unwrap();
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(log.clone())
        .with_ansi(false);
    let subscriber = tracing_subscriber::registry().with(layer);
    let payload = "x".repeat(1000);
    tracing::subscriber::with_default(subscriber, || {
        for index in 0..5000_u32 {
            tracing::info!(target: "deezly_app::test", "line {index:05} {payload}");
        }
    });
    log.flush().unwrap();
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_writer(log.clone())
                .with_ansi(false),
        ),
        || {
            tracing::info!(target: "deezly_app::test", "FINAL-MARKER");
        },
    );
    log.flush().unwrap();

    let mut names: Vec<String> = fs::read_dir(&logs)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![LOG_FILE_NAME.to_owned(), LOG_BACKUP_NAME.to_owned()],
        "the bounded writer keeps exactly the active and one backup file"
    );
    let active_path = logs.join(LOG_FILE_NAME);
    let backup_path = logs.join(LOG_BACKUP_NAME);
    let active_len = fs::metadata(&active_path).unwrap().len();
    let backup_len = fs::metadata(&backup_path).unwrap().len();
    assert!(active_len > 0 && active_len <= LOG_FILE_MAX_BYTES);
    assert!(backup_len > 0 && backup_len <= LOG_FILE_MAX_BYTES);
    let active = fs::read_to_string(&active_path).unwrap();
    let backup = fs::read_to_string(&backup_path).unwrap();
    assert!(
        active.contains("FINAL-MARKER"),
        "newest line is in the active file"
    );
    let active_indices = line_indices(&active);
    let backup_indices = line_indices(&backup);
    let oldest_active = active_indices.iter().min().copied().unwrap();
    let oldest_backup = backup_indices.iter().min().copied().unwrap();
    assert!(
        oldest_backup < oldest_active,
        "backup holds older lines than the active file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&logs).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "log directory is private to the user");
    }
}

#[test]
fn startup_caps_oversized_existing_log_files() {
    let directory = tempfile::tempdir().unwrap();
    let logs = directory.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    let max = usize::try_from(LOG_FILE_MAX_BYTES).unwrap();
    let mut current = vec![b'a'; max + 10];
    current.extend_from_slice(b"CURRENT-TAIL");
    let mut backup = vec![b'b'; max + 20];
    backup.extend_from_slice(b"BACKUP-TAIL");
    fs::write(logs.join(LOG_FILE_NAME), current).unwrap();
    fs::write(logs.join(LOG_BACKUP_NAME), backup).unwrap();
    let log = RotatingLog::new(&logs).unwrap();
    log.flush().unwrap();
    let active_path = logs.join(LOG_FILE_NAME);
    let backup_path = logs.join(LOG_BACKUP_NAME);
    let active_len = fs::metadata(&active_path).unwrap().len();
    let backup_len = fs::metadata(&backup_path).unwrap().len();
    assert!(
        active_len <= LOG_FILE_MAX_BYTES,
        "existing active file is capped at startup: {active_len}"
    );
    assert!(
        backup_len <= LOG_FILE_MAX_BYTES,
        "existing backup file is capped at startup: {backup_len}"
    );
    let active = fs::read(&active_path).unwrap();
    let backup = fs::read(&backup_path).unwrap();
    assert!(active.ends_with(b"CURRENT-TAIL"));
    assert!(backup.ends_with(b"BACKUP-TAIL"));
    assert_eq!(active.len(), max);
    assert_eq!(backup.len(), max);
}

#[test]
fn panic_hook_logs_only_message_and_location() {
    let capture = SharedCapture::default();
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(capture.clone())
        .with_ansi(false);
    let subscriber = tracing_subscriber::registry().with(layer);
    let previous = panic::take_hook();
    install_panic_hook();
    let result = tracing::subscriber::with_default(subscriber, || {
        panic::catch_unwind(AssertUnwindSafe(|| {
            panic!("synthetic panic message for hook test");
        }))
    });
    panic::set_hook(previous);
    assert!(result.is_err(), "the caught panic unwinds");
    let text = capture.text();
    assert!(
        text.contains("synthetic panic message for hook test"),
        "{text}"
    );
    assert!(text.contains("panic at "), "{text}");
    assert!(
        text.contains("log_file.rs:"),
        "panic location is recorded: {text}"
    );
    assert!(
        !text.contains("RUST_BACKTRACE"),
        "hook adds no backtrace hint: {text}"
    );
    assert!(
        !text.contains("note: run with"),
        "hook does not use the default panic printer: {text}"
    );
}

#[test]
fn default_log_directory_lives_next_to_the_default_store() {
    let database = SqliteStore::default_database_path().unwrap();
    let logs = default_log_directory().unwrap();
    assert_eq!(
        logs.file_name().and_then(|name| name.to_str()),
        Some("logs")
    );
    assert_eq!(logs.parent(), database.parent());
}
