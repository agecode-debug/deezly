# ADR 0009 — Local Storage and Format

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-403, REQ-405, REQ-501, REQ-503, REQ-504, REQ-601, REQ-706; AGENT.md §7.B; ADR 0002, ADR 0003, ADR 0008, ADR 0013
- Evidence: `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-prototypes.md`, `docs/research/2026-12-27-platform-distribution-ci.md`

## Context and constraints

- Local data lives in the user's Application Support directory; the schema is versioned; a corrupt or unreadable store is detected and quarantined with an error message, without crash and without losing unrelated files (REQ-501).
- A full disk or write failure surfaces an error and does not crash or corrupt existing data (REQ-504).
- Queue and playback position are restored at next launch, or explicitly reset when content is no longer available (REQ-405); local playlists are stored locally (REQ-403).
- Local audio files are read-only and never copied; the local library index, playlists and favourites are persistent user data, distinct from the metadata cache (ADR 0008).
- Sandbox (ADR 0013): persistent access to user-selected folders uses app-scoped security-scoped bookmarks (`com.apple.security.files.bookmarks.app-scope`), stored as opaque blobs.
- No credentials in the database (ADR 0007).
- Verified: rusqlite 0.44.0 (MIT, MSRV 1.89.0) with `bundled` SQLite; `directories` 6.0.0 (MIT OR Apache-2.0, MSRV not listed); G1 spike opened an in-memory SQLite database, created a table and read `PRAGMA user_version` = 1 (`docs/research/2026-12-27-prototypes.md`). redb 5.0.1 (MIT OR Apache-2.0, MSRV 1.90) exists as a pure-Rust alternative; not exercised in the spike.

## Questions

1. Which storage engine and file layout?
2. How are schema versions, migrations and corruption handled?
3. How are writes kept safe on failure, and what data is stored where?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. SQLite via rusqlite (bundled), single writer actor** | One database file; relational tables for playlists, index, settings; JSON snapshot for the queue; `PRAGMA user_version` migrations | Transactions, foreign keys, SQL queries for playlists/search; in-memory databases for tests; bundled SQLite removes system-version drift; spike-verified | Compiles SQLite C source via `cc`; one file plus WAL side files; SQL strings to review |
| B. redb 5.0.1 (pure-Rust KV store) | Embedded key-value tables | Pure Rust, no C build; ACID | Key encoding and secondary indexes (playlist ordering, queries) written by hand; smaller ecosystem; not exercised in the spike |
| C. JSON/TOML files with atomic rename | One file per domain object | Readable, trivial to debug | No transactions across files; corruption of one file loses all its data; locking and partial-write handling by hand |
| Minimal option: one JSON snapshot | Single file rewritten on each change | Least code | Rewrite risk on crash, no queries, whole-file corruption loses everything |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Requirement fit (migrations, transactions, corruption, queries) | 30 % | REQ-501, REQ-504, REQ-403, REQ-405 directly supported |
| C2 Data integrity and concurrency | 20 % | Atomic writes, consistent reads, failure rollback |
| C3 Testability and tooling | 15 % | In-memory tests, fixtures, inspection tools |
| C4 Dependency and licence risk | 15 % | Licence compatibility, build requirements, maintenance |
| C5 Simplicity and maintenance | 10 % | Code and schema to maintain |
| C6 Footprint | 10 % | Binary size and memory |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (30 %) | 5 | 3 | 2 | 1 |
| C2 (20 %) | 5 | 4 | 2 | 1 |
| C3 (15 %) | 5 | 4 | 3 | 2 |
| C4 (15 %) | 4 | 5 | 5 | 5 |
| C5 (10 %) | 4 | 3 | 4 | 5 |
| C6 (10 %) | 4 | 5 | 5 | 5 |
| **Weighted total** | **4.65** | **3.85** | **3.10** | **2.55** |

## Decision

Adopt **Option A**.

**Location and files**

- Directory: the platform Application Support directory for the bundle identifier `app.deezly.music` (ADR 0013), resolved with `directories` 6.0.0; inside the sandbox container when the app is sandboxed.
- Files: `deezly.db`, plus SQLite side files `deezly.db-wal`, `deezly.db-shm` while WAL is active. Logs live in `logs/` (ADR 0010).
- File mode `0600` at creation; the directory is created by the app and is not synchronised to iCloud.
- `deezly-store` owns the only connection. It runs as a store actor: requests arrive on a bounded channel and are executed off the UI and runtime worker threads (rusqlite is synchronous, `tokio::task::spawn_blocking` or a dedicated thread); results return as values. Readers never share a connection across threads.

**Connection settings**

- `PRAGMA journal_mode = WAL`, `PRAGMA foreign_keys = ON`, `PRAGMA synchronous = NORMAL` (safe with WAL), `busy_timeout = 5000` ms. Pragmas are applied at open and verified by a test.

**Schema version 1 (concepts; exact columns fixed at M1)**

| Table | Content | Notes |
|---|---|---|
| `settings` | `key`, `value` (text) | Theme preference, language override, volume, window size/position (REQ-706), last active provider |
| `library_folders` | folder id, security-scoped bookmark blob, display path, added_at | Bookmarks resolve access at launch (ADR 0013) |
| `library_tracks` | track id, relative path or bookmark reference, tags (title, artist, album, track/disc number, year, genre), duration, codec, sample rate, bit depth, channels, file size, mtime | Rebuildable by rescanning; files stay read-only |
| `local_favourites` | track id, added_at | REQ-404 |
| `local_playlists`, `local_playlist_tracks` | playlist id, name, timestamps; playlist id, position, track id | REQ-403; position is the ordering key |
| `queue_snapshot` | single row: JSON document (schema version, items with provider id, track id and display metadata, current index, position ms, shuffle, repeat mode), updated_at | REQ-405 |
| `metadata_cache` | provider metadata cache | ADR 0008 |

**Migrations**

- `PRAGMA user_version` holds the schema version (starts at 1). Migrations are an ordered list of SQL scripts in `deezly-store/src/migrations/`; each runs in its own transaction and bumps `user_version` in the same transaction.
- `user_version` lower than the app's: migrate forward. `user_version` higher than the app's (older app opened after an upgrade): the app refuses to open the store read-write and shows "This library was created by a newer version of Deezly" without touching the file. Downgrades are not supported.
- A migration failure rolls back that migration and leaves the previous version intact; the app reports the error and continues with the previous schema if it can still read it, otherwise quarantines.

**Corruption and quarantine (REQ-501)**

- On open, the store runs `PRAGMA quick_check` and checks the schema version. If opening fails with a corruption or not-a-database error, or `quick_check` returns anything other than `ok`:
  1. close the connection;
  2. rename `deezly.db` to `deezly.db.corrupt-<UTC timestamp>` and the matching `-wal`/`-shm` files with the same prefix (best effort; failures are reported, not fatal);
  3. create a fresh empty database and show a non-blocking message with the quarantine file name, stating that the listener can keep or delete it;
  4. never delete or rename any other file in the directory.
- An unreadable `queue_snapshot` JSON document is discarded alone (message "Queue could not be restored"), the rest of the store is kept (REQ-405).
- A `metadata_cache` problem never triggers quarantine of the user's playlists: cache rows are validated per entry and deleted on decode failure (ADR 0008).

**Write failures and full disk (REQ-504)**

- Every mutation runs in a transaction; on error it rolls back and returns a typed store error to `deezly-app`, which surfaces a message in the UI. The connection stays usable when SQLite reports `SQLITE_FULL` after rollback; the app does not crash.
- Queue snapshot writes are debounced (at most one write per 2 s while the queue changes) and flushed on pause and quit; playback position is written every 5 s while playing and on pause, seek and quit.

**Account-scoped cleanup**

- Sign-out (ADR 0007) deletes the provider's `metadata_cache` rows, removes items belonging to that provider from `queue_snapshot` (rewriting the JSON document) and clears that provider's in-memory state. Local playlists, local favourites, the library index, settings and other providers' data stay.

## Consequences

- Positive: transactional integrity; SQL makes playlist ordering and local search simple; in-memory tests; one file to inspect; explicit corruption path.
- Negative: bundled SQLite adds C compilation (`cc`) to builds and some binary size; WAL side files; schema migrations need discipline.
- Accepted debt: schema is defined at M1; no automatic backup/export/import in v1 (the file can be copied while the app is closed; WAL checkpoint on close makes that safe).

## Re-examination conditions

- rusqlite bundled build breaks on a new toolchain or macOS without a fast fix.
- A workload appears that SQL cannot serve efficiently (for example a multi-million-track local index; measure at M4 and revisit with FTS5 or a different engine).
- Corrupt-store fault injection shows any path losing unrelated files or crashing.
- Database file size growth is not reclaimed after cache purge or queue trimming in practice.

## Sources

- `docs/research/2026-12-27-rust-dependencies.md` (rusqlite 0.44.0, redb 5.0.1, directories 6.0.0, tempfile 3.27.0)
- `docs/research/2026-12-27-prototypes.md` (SQLite `user_version` spike)
- SPEC REQ-403, REQ-405, REQ-501, REQ-503, REQ-504; AGENT.md §8.2 (fault injection: disk full, corrupt store)
