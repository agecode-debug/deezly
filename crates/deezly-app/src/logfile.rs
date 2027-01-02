//! Bounded local log file with two-file rotation and panic hook (ADR 0010,
//! NFR-011).
//!
//! Log lines are formatted by `tracing` and handed to a dedicated writer
//! thread through a bounded channel; the emitting thread never blocks on disk
//! I/O. The active file `logs/deezly.log` and one backup `logs/deezly.log.1`
//! are each capped at 2 MiB, so the local log directory stays bounded to
//! 4 MiB. The panic hook records only the panic message and source location.

use std::any::Any;
use std::error::Error;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use deezly_domain::store::StoreError;
use deezly_store::SqliteStore;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;

use crate::logging::log_filter_from_env;

/// Maximum size of each local log file in bytes (2 MiB).
pub const LOG_FILE_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Active local log file name.
pub const LOG_FILE_NAME: &str = "deezly.log";
/// Backup local log file name after the first rotation.
pub const LOG_BACKUP_NAME: &str = "deezly.log.1";
/// Bounded number of pending log lines between emitting threads and the writer.
const LOG_QUEUE_CAPACITY: usize = 256;
const PANIC_TARGET: &str = "deezly_app::panic";

/// Returns the default logs directory under Application Support.
///
/// The directory is not created by this call.
pub fn default_log_directory() -> Result<PathBuf, StoreError> {
    let database = SqliteStore::default_database_path()?;
    let directory = database.parent().ok_or_else(|| {
        StoreError::Environment("default store path has no parent directory".to_owned())
    })?;
    Ok(directory.join("logs"))
}

enum LogCommand {
    Line(Vec<u8>),
    Flush(SyncSender<()>),
}

struct Inner {
    directory: PathBuf,
    sender: Mutex<Option<SyncSender<LogCommand>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.sender.lock() {
            drop(guard.take());
        }
        let worker = self.worker.lock().ok().and_then(|mut guard| guard.take());
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }
}

/// Clonable handle to the rotating local log writer thread.
#[derive(Clone)]
pub struct RotatingLog {
    inner: Arc<Inner>,
}

impl fmt::Debug for RotatingLog {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RotatingLog")
            .field("directory", &self.inner.directory)
            .finish_non_exhaustive()
    }
}

impl RotatingLog {
    /// Creates the logs directory and starts the bounded writer thread.
    ///
    /// Existing files larger than [`LOG_FILE_MAX_BYTES`] are capped to their
    /// newest bytes at startup, so the two-file bound also holds for files left
    /// by an earlier run. The active file is opened in append mode; the worker
    /// rotates it to `deezly.log.1` when it would exceed the limit.
    pub fn new(directory: impl AsRef<Path>) -> io::Result<Self> {
        let directory = directory.as_ref().to_path_buf();
        fs::create_dir_all(&directory)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&directory, fs::Permissions::from_mode(0o700));
        }
        let current_path = directory.join(LOG_FILE_NAME);
        cap_existing_file(&current_path, LOG_FILE_MAX_BYTES)?;
        cap_existing_file(&directory.join(LOG_BACKUP_NAME), LOG_FILE_MAX_BYTES)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current_path)?;
        let size = file.metadata()?.len();
        let (sender, receiver) = mpsc::sync_channel::<LogCommand>(LOG_QUEUE_CAPACITY);
        let worker_dir = directory.clone();
        let worker = thread::Builder::new()
            .name("deezly-log-writer".to_owned())
            .spawn(move || writer_loop(&worker_dir, file, size, &receiver))?;
        Ok(Self {
            inner: Arc::new(Inner {
                directory,
                sender: Mutex::new(Some(sender)),
                worker: Mutex::new(Some(worker)),
            }),
        })
    }

    /// Returns the logs directory written by this sink.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.inner.directory
    }

    /// Waits until every line queued before the call is written to disk.
    pub fn flush(&self) -> io::Result<()> {
        let sender = self
            .inner
            .sender
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .ok_or_else(|| io::Error::other("log writer is closed"))?;
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        sender
            .send(LogCommand::Flush(ack_tx))
            .map_err(|_| io::Error::other("log writer is closed"))?;
        ack_rx
            .recv()
            .map_err(|_| io::Error::other("log writer stopped before flush"))
    }
}

impl<'a> MakeWriter<'a> for RotatingLog {
    type Writer = LogLineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        let sender = self
            .inner
            .sender
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        LogLineWriter {
            sender,
            buffer: Vec::new(),
        }
    }
}

/// Buffered log line writer that drops lines when the bounded queue is full.
pub struct LogLineWriter {
    sender: Option<SyncSender<LogCommand>>,
    buffer: Vec<u8>,
}

impl fmt::Debug for LogLineWriter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LogLineWriter")
            .field("buffered_bytes", &self.buffer.len())
            .finish_non_exhaustive()
    }
}

impl Write for LogLineWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for LogLineWriter {
    fn drop(&mut self) {
        let Some(sender) = self.sender.as_ref() else {
            return;
        };
        if self.buffer.is_empty() {
            return;
        }
        let line = std::mem::take(&mut self.buffer);
        if let Err(TrySendError::Full(_)) = sender.try_send(LogCommand::Line(line)) {
            // Bounded queue full: drop the line rather than block the emitter.
        }
    }
}

fn writer_loop(
    directory: &Path,
    mut file: File,
    mut size: u64,
    receiver: &mpsc::Receiver<LogCommand>,
) {
    let current_path = directory.join(LOG_FILE_NAME);
    let backup_path = directory.join(LOG_BACKUP_NAME);
    while let Ok(command) = receiver.recv() {
        match command {
            LogCommand::Line(line) => {
                write_bounded(&mut file, &current_path, &backup_path, &mut size, &line);
            }
            LogCommand::Flush(ack) => {
                let _ = file.flush();
                let _ = ack.send(());
            }
        }
    }
    let _ = file.flush();
}

fn write_bounded(
    file: &mut File,
    current_path: &Path,
    backup_path: &Path,
    size: &mut u64,
    line: &[u8],
) {
    let max = usize::try_from(LOG_FILE_MAX_BYTES).unwrap_or(usize::MAX);
    let mut offset = 0usize;
    while offset < line.len() {
        if *size >= LOG_FILE_MAX_BYTES && !rotate(file, current_path, backup_path, size) {
            return;
        }
        let current = usize::try_from(*size).unwrap_or(max);
        let remaining = max.saturating_sub(current);
        let take = remaining.min(line.len() - offset);
        if take == 0 {
            if !rotate(file, current_path, backup_path, size) {
                return;
            }
            continue;
        }
        if file.write_all(&line[offset..offset + take]).is_err() {
            return;
        }
        *size = size.saturating_add(u64::try_from(take).unwrap_or(u64::MAX));
        offset += take;
        if offset < line.len() && !rotate(file, current_path, backup_path, size) {
            return;
        }
    }
}

fn cap_existing_file(path: &Path, max_bytes: u64) -> io::Result<()> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let length = file.metadata()?.len();
    if length <= max_bytes {
        return Ok(());
    }
    let keep = usize::try_from(max_bytes).unwrap_or(usize::MAX);
    file.seek(SeekFrom::Start(length.saturating_sub(max_bytes)))?;
    let mut tail = Vec::with_capacity(keep);
    file.read_to_end(&mut tail)?;
    drop(file);
    fs::write(path, tail)
}

fn rotate(file: &mut File, current_path: &Path, backup_path: &Path, size: &mut u64) -> bool {
    if file.flush().is_err() {
        return false;
    }
    if backup_path.exists() && fs::remove_file(backup_path).is_err() {
        return false;
    }
    if fs::rename(current_path, backup_path).is_err() {
        return false;
    }
    let Ok(fresh) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(current_path)
    else {
        return false;
    };
    *file = fresh;
    *size = 0;
    true
}

/// Installs the panic hook that logs only the panic message and source
/// location.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let report = panic_report(info);
        tracing::error!(target: PANIC_TARGET, "{report}");
    }));
}

/// Formats a panic message and location without thread, environment, or
/// backtrace data.
#[must_use]
pub fn panic_report(info: &PanicHookInfo<'_>) -> String {
    let message = payload_message(info.payload());
    let location = info.location().map_or_else(
        || "unknown location".to_owned(),
        |location| {
            format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        },
    );
    format!("panic at {location}: {message}")
}

fn payload_message(payload: &(dyn Any + Send)) -> String {
    let borrowed = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned());
    borrowed
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic payload".to_owned())
}

/// Installs the stderr and rotating-file subscriber plus the panic hook.
///
/// Returns an error when a global subscriber is already installed or the log
/// directory cannot be created.
pub fn init_logging_with_file(log_directory: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
    let log = RotatingLog::new(log_directory)?;
    let stderr_layer = tracing_subscriber::fmt::layer().with_filter(log_filter_from_env());
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(log)
        .with_filter(log_filter_from_env());
    let subscriber = tracing_subscriber::registry()
        .with(stderr_layer)
        .with(file_layer);
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| -> Box<dyn Error + Send + Sync> { Box::new(error) })?;
    install_panic_hook();
    Ok(())
}
