-- Schema version 3: listener settings and bounded metadata cache (ADR 0008, ADR 0009, M4-R2).
-- Public catalogue entities only: search result pages and account-scoped data are rejected
-- by the entity_kind constraint. No audio or image content is stored.
CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE metadata_cache (
    provider_id TEXT NOT NULL,
    entity_kind TEXT NOT NULL CHECK (
        entity_kind IN ('artist', 'album', 'track', 'public_playlist')
    ),
    entity_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    fetched_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    PRIMARY KEY (provider_id, entity_kind, entity_id)
);

CREATE INDEX metadata_cache_last_used_idx ON metadata_cache (last_used_at);
CREATE INDEX metadata_cache_fetched_at_idx ON metadata_cache (fetched_at);
