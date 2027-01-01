//! Unofficial Deezer provider under the guardrails of AGENT.md R4 and ADR 0015.
//!
//! The crate implements the verified minimal surface: web gateway session and
//! account library, public catalogue and search without cookies, a shared
//! token-bucket rate limiter (1 request/s sustained, burst 5), and sanitised
//! error and log paths. Playback resolution, runtime key retrieval, in-memory
//! decryption and listen reporting are implemented under the same guardrails.
//!
//! No secret, session cookie, key, or signed URL is stored in this crate.

mod catalogue;
mod config;
mod crypto;
mod error;
mod gateway;
mod http;
mod key;
mod media;
mod provider;
mod rate_limit;
mod session;

pub use config::{ConfigError, DeezerConfig};
pub use provider::{DeezerProvider, declared_capabilities};
pub use session::DeezerEntitlement;

/// Provider identifier used in registries and snapshots.
pub const PROVIDER_ID: &str = "deezer";

/// Standard quality identifier (MP3 128 kb/s).
pub const QUALITY_MP3_128: &str = "MP3_128";
/// Better quality identifier (MP3 320 kb/s).
pub const QUALITY_MP3_320: &str = "MP3_320";
/// High Fidelity quality identifier (FLAC).
pub const QUALITY_FLAC: &str = "FLAC";

/// Localisation key for the standard quality tier.
pub const QUALITY_LABEL_STANDARD: &str = "quality.deezer.standard";
/// Localisation key for the better quality tier.
pub const QUALITY_LABEL_BETTER: &str = "quality.deezer.better";
/// Localisation key for the high-fidelity quality tier.
pub const QUALITY_LABEL_HIFI: &str = "quality.deezer.hifi";

/// Self-imposed request policy from ADR 0015 (not a Deezer quota).
pub const RATE_BUDGET: deezly_domain::model::RateBudget = deezly_domain::model::RateBudget {
    sustained_per_second: 1,
    burst: 5,
};
