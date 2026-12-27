# 2026-12-26 — Legal Playback Sources and Metadata Options

- Research date: 2026-12-26
- Question: If Deezer cannot legally provide full-track playback to an open-source native macOS client, which sources can provide legal full-track playback and metadata, under which terms?
- Used for: G0 decision dossier (`docs/g0/decision.md`) and SPEC.md capability matrix.
- Status: preliminary research; every source is re-verified at G1 and before implementation of its provider in M3.

## Summary table

| Source | Metadata | Full playback | Auth | Constraint for Deezly |
|---|---|---|---|---|
| Local files on disk | Yes (tags) | Yes (user's own files) | None | No third-party terms; DRM-protected files out of scope |
| OpenSubsonic / Subsonic server | Yes | Yes (user's own library) | User's server credentials | User-owned or self-hosted library; per-server terms |
| Bandcamp via Subsonic endpoint (open beta) | Yes | Yes (user's own purchases) | Subsonic credentials from Fan Settings | Beta; short list of supported clients; terms not verified |
| Audius | Yes | Yes (`/v1/tracks/{id}/stream`) | Read without credentials, keys for higher limits | Open Music License grants music players a streaming licence; session-only caching; revocable API terms |
| Jamendo | Yes | Yes (`/tracks/file`, stream or download) | `client_id`; OAuth2 for private data | Non-commercial only; mandatory credit and backlink; no offline cache; 35,000 requests/month |
| Internet Archive | Yes | Yes (per item) | None for reads | Legal status grey for consumer apps; restrict to explicit PD/CC items |
| MusicBrainz | Yes | No | None, User-Agent required | Metadata only; core CC0, supplementary CC BY-NC-SA 3.0; 1 request/s |
| Cover Art Archive | Artwork | No | None | Images copyrighted by their owners; no licence granted |
| ListenBrainz | Scrobbling | No | User token for writes | CC0 data; 1 request/s; User-Agent required |
| Last.fm | Scrobbling/context | No | API key; Pro account required | Small non-commercial personal projects only; 2 req/s, 50k req/month |

## Findings

### Local music library

- The user's own audio files need no third-party terms. No account, no network, no rate limit, no attribution requirement.
- Metadata and decoding library candidates for G1 (preliminary, re-verify at G1): `lofty` for tags and `Symphonia` for decoding (FLAC, ALAC, AAC/MP4, MP3, Ogg Vorbis, WAV, Opus and others). Sources: https://github.com/Serial-ATA/lofty-rs, https://docs.rs/lofty/latest, https://github.com/pdeljanov/Symphonia, https://crates.io/crates/lofty. Licences reported: lofty MIT OR Apache-2.0; Symphonia MPL-2.0. DRM-protected files are out of scope.
- Sandbox access to the user's Music folder requires macOS user consent; to verify against Apple documentation at G1.

### OpenSubsonic / Subsonic

- Open, collaboratively maintained API specification compatible with the Subsonic API: https://opensubsonic.github.io/docs, https://subsonic.org/pages/api.jsp. Offers library browsing, search, playlists, and streaming (`/rest/stream`) from the user's own server (for example Navidrome).
- Legal position is the same as local files: the user streams their own library from their own server. Licence of the specification text and per-server terms not verified.
- Bandcamp (2026-07-16) announced an OpenSubsonic-compatible endpoint for a user's own Bandcamp purchases: https://blog.bandcamp.com/2026/07/16/discover-improvements-and-subsonic-implementation. Credentials come from Fan Settings; server `https://bandcamp.com/api/subsonic`. Open beta, explicitly supported client list is short; Bandcamp terms for this endpoint not verified.

### Audius

- REST API at `https://api.audius.co` for users, tracks, playlists, and explore; stream endpoint `GET /v1/tracks/{id}/stream` returns the streamable MP3 and accepts `Range`; OpenAPI declares read operations without security requirements: https://docs.audius.co/api, https://api.audius.co/v1/swagger.yaml.
- Auth: read endpoints work without credentials; API key raises rate limits; writes need API key and secret; OAuth2 Authorization Code + PKCE for user-scoped actions.
- Limits: free plan 10 requests/s and 500,000 requests/month: https://api.audius.co/plans.
- Content licence: Open Music License (updated 2025-07-02) grants "Music Players" a worldwide, royalty-free right to stream licensed material (§1.2); attribution required for commercial licensing (§1.5); uploaders may attach an Alternative License URI (§1.3): https://audius.org/open-music-license.pdf.
- API Terms (updated 2025-07-02): revocable licence, no ML training, no scraping, session-only caching ("cached content must become inaccessible upon termination of the session"): https://audius.co/documents/ApiTerms.pdf. Artists can opt out of API access; tracks can disappear: https://audius.co/documents/TermsOfUse.pdf.
- Flags: bespoke protocol licence, not label licences; not a catalogue of the whole market. Legacy keyless `app_name` flow not verified in current docs.

### Jamendo

- `GET /v3.0/tracks/file` with `client_id`, `id`, `audioformat` (`mp31`, `mp32`, `ogg`, `flac`), `action=stream|download` redirects to the audio file: https://developer.jamendo.com/v3.0/tracks/file.
- Terms (last modified 2013-09-17): free for non-commercial use only; commercial use needs a sales agreement; applications must not cache content beyond what is needed to operate, must not offer offline access, and must not replicate Jamendo's experience: https://devportal.jamendo.com/api_terms_of_use.
- Attribution (§4.1): credit artists and Jamendo as provider, direct backlink per item, unmodified Jamendo buttons/logos; do not put "jamendo" in the app name (§4.2).
- Limits: 35,000 API requests/month on the non-commercial plan: https://developer.jamendo.com/.
- Flags: whether `action=stream` is refused for tracks with `audiodownload_allowed=false` is not documented (only downloads are). Jamendo consumer terms also prohibit AI/ML use.

### Internet Archive

- Search API `https://archive.org/advancedsearch.php`; metadata `https://archive.org/metadata/{identifier}`; files at `https://archive.org/download/{identifier}/{file}`: https://archive.org/help/aboutsearch.htm, https://archive.org/developers/md-read.html.
- Terms (dated 2014-12-31): access "granted for scholarship and research purposes only"; if a Creative Commons or other licence is declared for an item, that licence governs use: https://archive.org/about/terms. Archive does not guarantee rights status: https://help.archive.org/help/rights.
- Automated access: descriptive User-Agent (tool name + version), delays, honour 429 and Retry-After: https://archive.org/developers/bots.html.
- Flag: unresolved legal risk for a consumer music app; only opt-in items with explicit PD/CC licence metadata should ever be exposed.

### MusicBrainz, Cover Art Archive, ListenBrainz, Last.fm

- MusicBrainz API: metadata only; no API key; meaningful User-Agent required; one request per second per client IP, 503 when exceeded: https://musicbrainz.org/doc/MusicBrainz_API/FAQ, https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting.
- MusicBrainz data licence: core data CC0; supplementary data (tags, ratings, annotations, derived statistics) CC BY-NC-SA 3.0: https://musicbrainz.org/doc/MusicBrainz_Database, https://musicbrainz.org/doc/About/Data_License.
- Cover Art Archive: images "copyrighted by their respective copyright owners", use at own risk: http://coverartarchive.org/, https://musicbrainz.org/doc/Cover_Art_Archive/API.
- ListenBrainz API: private token for submissions, 1 request/s, User-Agent required; public data CC0: https://listenbrainz.readthedocs.io/en/latest/users/api/index.html, https://listenbrainz.org/data.
- Last.fm API Terms: Pro account required for API use other than scrobbling; small non-commercial personal projects; 2 requests/s averaged, 50,000 requests/month, at most 3 active keys: https://www.last.fm/api/tos. Optional at most.

## Impact

1. The only sources with zero third-party compliance surface are the user's own library: local files and a self-hosted OpenSubsonic/Subsonic server.
2. Audius is the strongest candidate for a first third-party streaming provider: its published licence explicitly grants music-player streaming rights and read access needs no approval. Risks: bespoke licence, revocable terms, partial catalogue, session-only caching.
3. Jamendo is usable only while the project stays non-commercial, with mandatory attribution and backlinks and no offline caching.
4. Internet Archive is opt-in, per-item licensed, and legally uncertain for a consumer app; not a v1 dependency.
5. MusicBrainz core (CC0) and ListenBrainz are optional metadata/scrobbling integrations, not playback sources.

## Not verified

- Jamendo behaviour of `action=stream` for tracks with `audiodownload_allowed=false`.
- Bandcamp Subsonic endpoint terms and acceptance of unlisted clients.
- OpenSubsonic specification licence and individual server terms.
- Any Internet Archive permission for consumer streaming clients.
- Audius legacy keyless `app_name` flow; current official docs describe API keys/OAuth.
- Exact dependency versions and licences of `lofty` and `Symphonia` (to verify at G1).
