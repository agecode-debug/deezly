//! Local SQLite persistence for Deezly (ADR 0002, ADR 0009).
//!
//! The store owns one SQLite connection on a dedicated worker thread named
//! `deezly-store`. Callers submit jobs through a bounded, executor-agnostic
//! queue and await a one-shot reply, so blocking SQLite work never runs on the
//! caller thread. Schema version 1 covers the tables used in M2
//! (`local_playlists`, `local_playlist_tracks`, `queue_snapshot`); other tables
//! arrive by migration with their features.

pub(crate) mod actor;
pub(crate) mod migrations;
mod store;
#[cfg(test)]
mod tests;

pub use migrations::SCHEMA_VERSION;
pub use store::{APP_DIR_NAME, DATABASE_FILE_NAME, OpenedStore, Quarantine, SqliteStore};
