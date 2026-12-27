//! Composition root and provider-agnostic presentation logic for Deezly
//! (ADRs 0002 and 0003).
//!
//! Provider construction and registration live only in [`providers`] (ADR 0002
//! rule 4). [`presentation`] derives action availability, quality options and
//! error message keys from domain capabilities and errors only (REQ-103,
//! REQ-106, REQ-307); it has no UI-framework dependency. The supervisor actor,
//! playback orchestration, and command/event API arrive at M4.

pub mod presentation;
pub mod providers;
