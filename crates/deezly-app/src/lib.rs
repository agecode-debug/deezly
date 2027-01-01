//! Composition root and provider-agnostic presentation logic for Deezly
//! (ADRs 0002 and 0003).
//!
//! Provider construction and registration live only in [`providers`] (ADR 0002
//! rule 4). [`presentation`] derives action availability, quality options and
//! error message keys from domain capabilities and errors only (REQ-103,
//! REQ-106, REQ-307); it has no UI-framework dependency. [`session`] handles
//! session expiry and sign-out cleanup (REQ-601, REQ-604, TM-20),
//! [`library`] exposes local favourites through the store port (REQ-404),
//! [`notice`] holds the ADR 0015 unofficial notice text (REQ-211), and
//! [`logging`] restricts log targets to Deezly crates (ADR 0010, REQ-602).
//! The supervisor actor, playback orchestration, and command/event API arrive
//! at M4.

pub mod library;
pub mod logging;
pub mod notice;
pub mod presentation;
pub mod providers;
pub mod runtime;
pub mod session;
