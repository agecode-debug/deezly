//! Audio decoding, resampling, and output pipeline (ADR 0005).
//!
//! Decoded audio stays in memory. Nothing in this crate knows about providers
//! or stream decryption.
