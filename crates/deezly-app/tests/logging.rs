//! Logging target filter tests (ADR 0010, REQ-602, NFR-011, TM-02).
//!
//! The subscriber uses the app filter directly, without any additional target
//! restriction, and captures events from both Deezly and dependency-like
//! targets.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers capture formatted log output in memory"
)]

mod support;

use deezly_app::logging::{log_filter, log_filter_from_directive};
use support::SharedCapture;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::prelude::*;

fn capture_with(filter: Targets, emit: impl FnOnce()) -> String {
    let capture = SharedCapture::default();
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(capture.clone())
        .with_ansi(false)
        .with_filter(filter);
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, emit);
    capture.text()
}

fn emit_deezy_and_third_party() {
    tracing::trace!(target: "hyper::proto::h1", "third-party trace line");
    tracing::debug!(target: "reqwest::connect", "third-party debug header");
    tracing::info!(target: "h2::codec", "third-party info line");
    tracing::debug!(target: "deezly_provider_deezer::http", "deezy provider debug line");
    tracing::info!(target: "deezly_app::session", "deezy session info line");
}

#[test]
fn default_filter_keeps_deezy_info_and_hides_debug_and_third_party() {
    let text = capture_with(log_filter(false), emit_deezy_and_third_party);
    assert!(text.contains("deezy session info line"), "{text}");
    assert!(!text.contains("deezy provider debug line"), "{text}");
    assert!(!text.contains("third-party"), "{text}");
}

#[test]
fn verbose_filter_captures_deezy_debug_and_never_third_party() {
    let text = capture_with(log_filter(true), emit_deezy_and_third_party);
    assert!(text.contains("deezy session info line"), "{text}");
    assert!(text.contains("deezy provider debug line"), "{text}");
    assert!(!text.contains("third-party"), "{text}");
}

#[test]
fn directive_never_enables_third_party_targets() {
    let text = capture_with(
        log_filter_from_directive(Some("deezly=debug,reqwest=trace,hyper=debug")),
        emit_deezy_and_third_party,
    );
    assert!(text.contains("deezy provider debug line"), "{text}");
    assert!(text.contains("deezy session info line"), "{text}");
    assert!(!text.contains("third-party"), "{text}");

    let quiet = capture_with(
        log_filter_from_directive(Some("info")),
        emit_deezy_and_third_party,
    );
    assert!(quiet.contains("deezy session info line"), "{quiet}");
    assert!(!quiet.contains("deezy provider debug line"), "{quiet}");
    assert!(!quiet.contains("third-party"), "{quiet}");
}
