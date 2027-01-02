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
//! [`core`] is the M4 supervisor actor: non-blocking command handle, bounded
//! event channel, immutable view model, playback orchestration, persistence,
//! metadata cache read-through, settings and measurement. [`cache`],
//! [`settings`], [`measure`], [`logfile`] and [`clock`] provide the supporting
//! services; no module depends on a UI framework.

pub mod cache;
pub mod clock;
pub mod core;
pub mod library;
pub mod logfile;
pub mod logging;
pub mod measure;
pub mod notice;
pub mod presentation;
pub mod providers;
pub mod runtime;
pub mod session;
pub mod settings;
