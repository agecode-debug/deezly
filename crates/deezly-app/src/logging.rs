//! Local logging configuration restricted to Deezly crates (ADR 0010, REQ-602,
//! NFR-011).
//!
//! Third-party crates (HTTP client, TLS, runtime) never receive an enabled
//! target, even when verbose logging is requested through `DEEZLY_LOG`:
//! dependency targets can include request headers at trace level (recorded in
//! `docs/verification/traceability.md`, M3 increment 4). Release builds log at
//! `info` for Deezly crates; `debug` or `trace` in `DEEZLY_LOG` enables verbose
//! logging for those crates only. Bounded local log files and rotation live in
//! [`crate::logfile`] (`init_logging_with_file` installs stderr, file and
//! panic-hook logging).

use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::prelude::*;

/// Crate targets that may emit logs; every other target stays off.
pub const DEEZLY_TARGETS: [&str; 10] = [
    "deezly_app",
    "deezly_audio",
    "deezly_domain",
    "deezly_keychain",
    "deezly_provider_contract",
    "deezly_provider_deezer",
    "deezly_provider_fake",
    "deezly_provider_local",
    "deezly_store",
    "deezly_ui",
];

/// Builds the log filter: `info` by default, `debug` when `verbose` is true,
/// and every target outside [`DEEZLY_TARGETS`] off.
#[must_use]
pub fn log_filter(verbose: bool) -> Targets {
    let level = if verbose {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };
    let mut targets = Targets::new().with_default(LevelFilter::OFF);
    for target in DEEZLY_TARGETS {
        targets = targets.with_target(target, level);
    }
    targets
}

/// Builds the log filter from a `DEEZLY_LOG` directive.
///
/// Only a value containing `debug` or `trace` (case-insensitive) enables
/// verbose logging for Deezly targets. Any other value keeps the default
/// `info` level. Third-party targets are never enabled, whatever the value.
#[must_use]
pub fn log_filter_from_directive(directive: Option<&str>) -> Targets {
    let verbose = directive.is_some_and(|value| {
        let lower = value.trim().to_ascii_lowercase();
        lower.contains("debug") || lower.contains("trace")
    });
    log_filter(verbose)
}

/// Builds the log filter from the `DEEZLY_LOG` environment variable.
#[must_use]
pub fn log_filter_from_env() -> Targets {
    log_filter_from_directive(std::env::var("DEEZLY_LOG").ok().as_deref())
}

/// Installs the stderr subscriber with the target-restricted filter (ADR 0010).
///
/// Returns an error when a global subscriber is already installed. Use
/// [`crate::logfile::init_logging_with_file`] to add the rotating local file
/// and the panic hook.
pub fn init_logging() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let layer = tracing_subscriber::fmt::layer().with_filter(log_filter_from_env());
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { Box::new(error) })
}
