# 2026-12-27 — Deezer Unofficial Interface: Prior-Art Surface and Open Questions

- Research date: 2026-12-27
- Question: Which private web-player calls, stream protection and account rules does open-source prior art document, so the G1 architecture can bound the Deezer provider's surface and guardrails before any live test?
- Used for: ADR 0015 (unofficial Deezer provider), ADR 0006 (capability matrix), ADR 0007 (session storage), `docs/compliance/deezer.md` §3.1/§6
- Method: public documentation of open-source prior-art projects (clearly labelled **secondary**), public Deezer Help pages, and the G0 compliance analysis. **No live request was sent to Deezer during G1**; no credential, cookie, key or account was used.

## 1. Prior-art references (secondary, accessed 2026-12-26/27)

| Project | What its public documentation states | URL |
|---|---|---|
| deezerd 0.2.0 (2026-11-18) | Headless Deezer daemon; public and private APIs; ARL authentication; Blowfish/MD5 decryption; audio and metadata in memory only; own account; one account per daemon; listen reports sent to Deezer; `TrackSession` resolves gateway lookup, media URL and key derivation once, then each `open()` is a ranged GET against the resolved CDN URL | https://docs.rs/deezerd/0.2.0/deezerd , https://lib.rs/r/crates/deezerd , https://docs.rs/deezerd-client/0.2.0/deezerd_client/deezer/struct.TrackSession.html |
| open_deez_nuts ADR 0002 | Private API route is "outside Deezer's developer terms"; Deezer can break or block it; legal status of stream decryption "not settled"; decryption key never in the repository — fetched at runtime from Deezer's web player and checked against a fingerprint, or supplied by the listener; no audio written to disk; every listen reported to Deezer; rate-limited requests; paying accounts only | https://github.com/Popoch39/open_deez_nuts/blob/main/docs/adr/0002-private-deezer-api-under-guardrails.md |
| pleezer::decrypt (docs.rs) | "Striped encryption pattern: content is divided into 2KB blocks; every third block is encrypted; encryption uses Blowfish in CBC mode; a fixed IV is used; the cipher is reset after each block"; no keys included; seeking supported with block alignment | https://docs.rs/pleezer/latest/pleezer/decrypt/index.html |
| dzr README | "No private deezer key in the source (auto-extracted from web player, also for legal reasons)"; no caching on disk | https://github.com/yne/dzr |
| DeezPortal README | "It uses the same undocumented calls as Deezer's web player, which can change at any time. It plays what your own subscription gives you, nothing more: no downloads, no ad skipping." | https://github.com/ahallais/portal-deezer |
| sonora source comments | Same two-API split: public `api.deezer.com` plus web gateway `gw-light.php` and `media.deezer.com/v1/get_url` | https://github.com/sonorahq/sonora/blob/main/crates/deezer/src/client.rs |
| G0 prior-art note | Consolidated findings of the above | `docs/research/2026-12-26-native-clients-prior-art.md` |

## 2. Surface documented by prior art (to verify at M3)

The examples below come only from the prior-art projects above; method names and parameters are **not verified** by a live call and must be checked during the M3 spike with the maintainer's own paid account (D2), outside CI.

- **Gateway**: `https://www.deezer.com/ajax/gw-light.php` (methods: session/user data such as `deezer.getUserData`, account library reads/writes for playlists and favourites, listen reporting; exact method names and parameters to verify at M3).
- **Stream URL resolution**: `https://media.deezer.com/v1/get_url` (prior art: returns encrypted stream URLs; called after gateway track lookup, before key derivation; exact request shape to verify at M3).
- **Catalogue metadata and search**: public `https://api.deezer.com` where it works; availability is uncertain (registrations closed 2026-11-30; platform "under review" 2026-12-19; unconfirmed January 2027 claims — see `docs/compliance/deezer.md` §4). Provider falls back to the account gateway or declares the capability unsupported.
- **Audio stream**: ranged GET against the resolved CDN URL (per deezerd `TrackSession`), supporting seek and bounded in-memory buffering.
- **Stream protection**: striped Blowfish-CBC over 2 KB blocks, every third block encrypted, fixed IV, cipher reset per block (pleezer docs); MD5 appears in the key derivation (deezerd: "Blowfish/MD5 decryption"). Exact key derivation, IV, block layout and key extraction from the web player must be verified at M3 against a synthetic fixture before enabling playback. No algorithm detail or key is copied into the repository from memory.
- **Key material**: obtained at runtime from the Deezer web player (prior art: parsed from the player's client code and checked against a fingerprint, or supplied per session by the listener). The G1 design stores the key only in memory (`zeroize` on drop), never in the repository, preferences, logs or database.
- **Decryption location**: inside the Deezer provider's streaming reader (in memory, chunked, bounded), before Symphonia decoding; the audio pipeline receives a plain byte stream and knows nothing about Deezer.

## 3. Account rules and quality tiers (public Deezer Help pages, accessed 2026-12-27)

- Audio quality (Help page updated 2026-07-28): desktop tiers Standard 128 kb/s MP3, Better 320 kb/s MP3, High Fidelity 1411 kb/s FLAC; free accounts limited to Basic/Standard; paid accounts limited only by HiFi availability. https://support.deezer.com/hc/en-gb/articles/115003865685
- HiFi (Help page updated 2026-10-14): the web player is listed among HiFi-capable clients; up to 24-bit/192 kHz FLAC for eligible paid subscribers since 2026-10-14, availability varying by track, subscription, country, app version, device and connection. https://support.deezer.com/hc/en-gb/articles/115004588345
- Consequence: the provider exposes Standard (128), Better (320) and HiFi (FLAC, up to 24/192 when the subscription entitles it); free accounts are refused for playback (REQ-210).

## 4. Guardrails mapped to design (AGENT.md R4; SPEC REQ-206 to REQ-211)

| Guardrail | Design element (ADR) |
|---|---|
| Session cookie (ARL) only in Keychain | ADR 0007: Keychain generic password via `security-framework`; in-memory fake for tests; sign-out deletes item and account-scoped rows |
| No secret or key in the repository | ADR 0015: runtime key retrieval from the web player; fingerprint check; CI secret scan (ADR 0012); fixtures synthetic |
| Runtime key retrieval, never persisted or logged | ADR 0015: `SecretBytes` with `zeroize`; provider-local key material; redacted logging (ADR 0010) |
| Audio decrypted and decoded in memory only, never on disk | ADR 0005 + ADR 0008: streaming decrypt in the provider reader → Symphonia → ring buffer → cpal; no audio cache, no download/export code path |
| Listen reports sent to Deezer | ADR 0015: report call on playback start (exact call verified at M3); captured by mock in contract tests |
| Rate limiting | ADR 0015: self-imposed token bucket (1 request/s sustained, burst 5), bounded retries with backoff, honour 429/Retry-After; numbers are product policy, not Deezer quotas |
| Paid accounts only, entitlement respected | ADR 0015: paid-plan check at sign-in and before playback; quality list limited to entitlement; no ad skipping |
| Minimal private surface (REQ-207) | ADR 0015: session/account library, stream URL, listen report only; catalogue/search via public API where available; lyrics, radio/Flow/Mix declared unsupported in v1 |
| Unofficial notice, neutral public name | ADR 0015: onboarding + About notice; working name Deezly only until neutral public name chosen (D3) |
| Private repository until legal advice | ADR 0011 + G1 report: no public release; no REMOTE configured |

## 5. Not verified (must be resolved at the M3 spike, with the maintainer's paid account only)

- Exact gateway method names, parameters, tokens and response shapes (session, playlists, favourites, listen report).
- Media URL request/response shape, CDN headers, range support, URL lifetime.
- Key retrieval method, key derivation (MD5 role), IV, block layout, fingerprint format.
- Listen-report timing/threshold expected by Deezer.
- Error codes for expired session, rate limiting, entitlement refusals.
- Pagination shape for account lists and public search.
- Current availability of unauthenticated `api.deezer.com` and any January 2027 change.
- Quality tier identifiers accepted by the web player and how entitlement is reported.
