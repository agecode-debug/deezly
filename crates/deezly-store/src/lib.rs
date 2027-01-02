//! Local SQLite persistence for Deezly (ADR 0002, ADR 0009).
//!
//! The store owns one SQLite connection on a dedicated worker thread named
//! `deezly-store`. Callers submit jobs through a bounded, executor-agnostic
//! queue and await a one-shot reply, so blocking SQLite work never runs on the
//! caller thread. Schema version 1 covers the M2 tables (`local_playlists`,
//! `local_playlist_tracks`, `queue_snapshot`); schema version 2 adds the local
//! library index (`library_folders`, `library_tracks`) and `local_favourites`
//! (M3, decision M3-R4); schema version 3 adds `settings` and the bounded
//! public-catalogue `metadata_cache` with purge and vacuum (M4, decision
//! M4-R2). Other tables arrive by migration with their features.

pub(crate) mod actor;
pub(crate) mod migrations;
mod store;
#[cfg(test)]
mod tests;

pub use migrations::SCHEMA_VERSION;
pub use store::{APP_DIR_NAME, DATABASE_FILE_NAME, OpenedStore, Quarantine, SqliteStore};
