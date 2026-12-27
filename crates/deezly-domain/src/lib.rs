//! Domain models, ports, and rules for Deezly.
//!
//! This crate has no I/O, no async runtime, no HTTP, no database, and no UI
//! (ADR 0002). It holds the entities, the provider port, the capability model,
//! the normalised error set (ADR 0006), the credential port (ADR 0007), the
//! local store ports (ADR 0009), and the provider-agnostic playback rules.

pub mod capability;
pub mod credential;
pub mod error;
pub mod favourites;
pub mod ids;
pub mod model;
pub mod page;
pub mod playback;
pub mod playlist;
pub mod provider;
pub mod queue;
pub mod search;
pub mod snapshot;
pub mod store;
