//! Ordered schema migrations (ADR 0009).

/// One migration script and the schema version it produces.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct Migration {
    /// Schema version after this migration ran.
    pub(crate) version: u32,
    /// SQL script executed in one transaction.
    pub(crate) sql: &'static str,
}

/// Schema version supported by this build.
pub const SCHEMA_VERSION: u32 = 3;

/// Ordered migration list; never edit an entry already released.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("0001_initial.sql"),
    },
    Migration {
        version: 2,
        sql: include_str!("0002_local_library.sql"),
    },
    Migration {
        version: 3,
        sql: include_str!("0003_settings_and_metadata_cache.sql"),
    },
];
