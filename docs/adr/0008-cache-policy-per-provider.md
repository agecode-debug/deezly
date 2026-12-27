# ADR 0008 — Cache Policy per Provider

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-209, REQ-502, REQ-503, REQ-504, NFR-004, NFR-005; AGENT.md §7.B; ADR 0005, ADR 0007, ADR 0009, ADR 0015
- Evidence: `docs/compliance/deezer.md` §3, §3.1, §6; `docs/research/2026-12-27-deezer-unofficial-interface.md`

## Context and constraints

- Streaming audio must never be written to disk (REQ-209, REQ-502); there is no download or export.
- The metadata cache must obey each provider's terms and be purgeable from Preferences; purge removes it from disk (REQ-503).
- `docs/compliance/deezer.md` §3: local storage of audio is Forbidden; local storage of Deezer images as cache is forbidden; an operational cache of artist and track names is "Authorized to confirm" (limit: operational cache, not a catalogue database); the terms forbid extracting Content into a separate database (§3.1, rules §6.3).
- The local library index (file metadata, playlists) is persistent user data, not a cache (ADR 0009).
- Cover art from providers is displayed from provider URLs; it must not be persisted on disk for Deezer.
- NFR-004: local-first, no tracking; REQ-601: sign-out deletes account-scoped data.

## Questions

1. What may be cached on disk, for how long, within which size, and with which eviction?
2. What is kept only in memory?
3. How are purge, sign-out, corruption and failures handled?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Bounded metadata cache in SQLite + memory-only images** | Public catalogue metadata (artists, albums, tracks) cached read-through in the local SQLite database: TTL 24 h, global cap 16 MiB, LRU eviction; cover art in a bounded in-memory LRU only; no audio cache anywhere | Avoids repeated metadata calls; stays inside "operational cache"; one storage engine (ADR 0009); easy purge by table | A size/TTL policy to maintain; stale data up to 24 h; database pages need vacuum to shrink file size |
| B. HTTP disk cache | Browser-style cache of provider responses (JSON, images) | Simple to plug into the HTTP client | Persists images and signed URLs (forbidden for Deezer); opaque content; hard to purge per table; privacy risk |
| C. Memory-only cache | No disk cache at all; in-memory LRU for metadata and images, cleared on exit | Simplest compliance; nothing to purge | Every launch re-fetches metadata; more requests, against the rate budget |
| Minimal option: no cache | Every view re-fetches | Least code | Wastes rate budget and network; poor navigation |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Compliance with provider terms and guardrails | 35 % | No audio, no image files, no Content database on disk |
| C2 Performance and usefulness | 20 % | Fewer requests, faster navigation within a session and across launches |
| C3 Privacy and purge | 15 % | Purge removes everything; sign-out removes account data; data minimisation |
| C4 Simplicity and corruption handling | 15 % | One mechanism, easy to test and recover |
| C5 Bounded footprint | 15 % | Hard cap on bytes written |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (35 %) | 5 | 1 | 5 | 5 |
| C2 (20 %) | 4 | 4 | 2 | 1 |
| C3 (15 %) | 4 | 2 | 5 | 5 |
| C4 (15 %) | 4 | 2 | 5 | 5 |
| C5 (15 %) | 5 | 2 | 5 | 5 |
| **Weighted total** | **4.50** | **2.05** | **4.40** | **4.20** |

## Decision

Adopt **Option A**.

**On disk (SQLite, ADR 0009)**

- Table `metadata_cache (provider_id, entity_kind, entity_id, payload_json, size_bytes, fetched_at, last_used_at)` with primary key `(provider_id, entity_kind, entity_id)`.
- Scope: **public catalogue entities only** — artist, album, track, public playlist metadata. Search result pages and account-scoped data (the user's playlists, favourites, profile) are never written to this table.
- Read-through: a hit younger than 24 h is used; an entry older than 24 h is re-fetched and replaced; on fetch failure a stale entry may be shown with a "stale" marker for at most 7 days, then deleted.
- Size: global cap 16 MiB across providers; entries larger than 64 KiB are not cached; when the cap is exceeded, least-recently-used entries are deleted until usage is below the cap. Usage is recomputed from `size_bytes` (no file-system walk).
- Maintenance: expired entries are deleted at startup and at most once per day while running; `PRAGMA incremental_vacuum` (or `VACUUM` at purge) returns freed pages, bounded to run only when free pages exceed 4 MiB.
- Per-provider policy value `CachePolicy { metadata_ttl: 24 h, max_entry_bytes: 64 KiB, image_disk_cache: false }`; a provider cannot enable image or audio disk caching without a new ADR.
- Writes happen through the store actor (ADR 0003); a cache write failure is logged and ignored — it never fails a user action.

**In memory only**

- Cover art: bounded LRU (32 MiB) of downloaded images, cleared on exit; never written to disk. Local files: artwork is read from the file's tags or folder at display time, not copied into app storage.
- Provider stream buffers and decrypted audio (ADR 0005) are pipeline memory, not a cache, and die with the pipeline.
- Local library files are read in place, read-only; never copied or cached.

**Forbidden by this ADR**

- Any audio cache for streaming providers (REQ-209, REQ-502); any image file cache; any HTTP response cache on disk; a catalogue database beyond the bounded operational cache.

**Purge and sign-out**

- Preferences → "Clear cache": deletes all `metadata_cache` rows and the in-memory image cache, then vacuums; reports reclaimed bytes; never touches settings, local playlists, local library index or queue snapshot (ADR 0009). Available without confirmation dialog only if the action is reversible — it is not, so a confirmation is shown.
- Sign-out (ADR 0007): deletes `metadata_cache` rows for that provider, queue snapshot items of that provider and in-memory images/metadata.
- Uninstall: all state lives under the Application Support directory and Keychain items listed in ADR 0007; removing them removes the cache.

**Corruption and failures**

- A cache payload that fails JSON decoding or schema validation is deleted and re-fetched; errors are counted in local logs without payload content.
- A corrupt or missing database is handled by the store quarantine procedure (ADR 0009); the cache is expendable and rebuilt empty.

## Consequences

- Positive: repeated navigation does not consume the Deezer rate budget; no forbidden data on disk; one purge path; hard 16 MiB bound.
- Negative: metadata can be stale up to 24 h (refresh available on demand by re-entering a view); extra table and policy code.
- Accepted debt: TTL, cap and the 7-day stale window are initial values to revisit with rate-limit measurements at M3; cache hit metrics are local only.

## Re-examination conditions

- A provider's terms explicitly allow image or audio caching (new ADR required to enable it).
- Measured cache hit rate is too low to justify the table, or rate-limit errors still occur with the cache.
- 16 MiB or 24 h proves inadequate or excessive in use.
- Search or account data must be cached for offline use (not planned; conflicts with v1 offline scope).

## Sources

- `docs/compliance/deezer.md` §3 (capability classification), §3.1, §6 rules 2–4
- SPEC REQ-209, REQ-502, REQ-503, REQ-504, REQ-601; AGENT.md §7.B
- `docs/research/2026-12-27-deezer-unofficial-interface.md` §4 (guardrails mapped to design)
