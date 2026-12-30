-- Schema version 2: local library index and local favourites (ADR 0009, M3-R4).
-- Bookmarks stay empty until M4 (decision M3-R4). No audio content is stored.
CREATE TABLE library_folders (
    id TEXT PRIMARY KEY NOT NULL,
    bookmark BLOB NOT NULL,
    display_path TEXT NOT NULL,
    added_at INTEGER NOT NULL
);

CREATE TABLE library_tracks (
    id TEXT PRIMARY KEY NOT NULL,
    folder_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    track_number INTEGER,
    disc_number INTEGER,
    year INTEGER,
    genre TEXT,
    duration_ms INTEGER,
    codec TEXT NOT NULL,
    sample_rate_hz INTEGER,
    bit_depth INTEGER,
    channels INTEGER,
    file_size INTEGER NOT NULL,
    modified_at INTEGER NOT NULL,
    UNIQUE (folder_id, relative_path),
    FOREIGN KEY (folder_id) REFERENCES library_folders (id) ON DELETE CASCADE
);

CREATE TABLE local_favourites (
    track_id TEXT PRIMARY KEY NOT NULL,
    added_at INTEGER NOT NULL
);
