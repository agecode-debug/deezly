# ADR 0015 — Unofficial Deezer Provider under Guardrails

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: AGENT.md R4 (exception), §7.C; SPEC O3, O4, N3, N5, REQ-203, REQ-205–REQ-211, REQ-307, REQ-603; ADR 0002, ADR 0003, ADR 0005, ADR 0006, ADR 0007, ADR 0008, ADR 0010, ADR 0012
- Evidence: `docs/compliance/deezer.md` (§3, §3.1, §6), `docs/research/2026-12-27-deezer-unofficial-interface.md`, `docs/research/2026-12-27-audio-stack.md` §6–§7, `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-prototypes.md`, `docs/g0/goal-clarification.md` §8

## Context and constraints

- Maintainer decision D0 (2026-12-26, Option 2): the Deezer provider is the primary provider and is **unofficial**; it uses Deezer's undocumented web-player interface with the listener's own paid account, under AGENT.md R4 and REQ-206 to REQ-211. These capabilities remain Forbidden by Deezer's terms and are an accepted risk, not an authorisation (`docs/compliance/deezer.md` §3.1).
- Guardrails (binding): ARL session cookie in the Keychain only; no secret or decryption key in the repository or logs; decryption key obtained at runtime from Deezer's web player (or supplied by the user), never hard-coded, persisted or logged; audio decrypted and decoded in memory only; no download or export; listen reports sent for played tracks; rate limiting; paid accounts only and subscription entitlement respected; minimal private surface; prominent unofficial notice; neutral public name before release.
- What is known at G1 comes from **public prior-art documentation only (secondary)**: gateway `https://www.deezer.com/ajax/gw-light.php` (session/user data, account library reads/writes, listen reporting), stream URL resolution `https://media.deezer.com/v1/get_url`, public catalogue `https://api.deezer.com` where it works, ranged GET on the resolved CDN URL, and a striped Blowfish-CBC scheme over 2 KB blocks where every third block is encrypted with a fixed IV and the cipher is reset per block; MD5 appears in the key derivation. Exact method names, parameters, key retrieval, IV, block indexing and fingerprint are **not verified** and are checked at M3.
- **No live request was sent to Deezer during G1**; no ARL, key or account was used. CI will never contact Deezer.
- Audio quality tiers (Deezer Help pages, 2026-12-27): Standard 128 kb/s MP3, Better 320 kb/s MP3, High Fidelity FLAC (1411 kb/s historical tier; web player listed as HiFi-capable since 2026-10-14, up to 24-bit/192 kHz for eligible subscribers depending on track, plan, country, app version, device and connection).
- Crates verified for this provider: md-5 0.11.0, blowfish 0.10.0, cbc 0.2.1, sha2 0.11.3, zeroize 1.9.2, reqwest 0.13.5 (`native-tls`, `json`, `stream`, `http2`, `charset`), serde/serde_json, tokio-util 0.7.20, httpmock 0.9.1 (tests). G1 spike: MD5 vector and a synthetic Blowfish-CBC round-trip pass (`docs/research/2026-12-27-prototypes.md`); this is not Deezer's scheme.
- Legal status of stream decryption is unsettled (prior art; Q-C6); the repository stays private until legal advice.

## Questions

1. Build the provider ourselves, reuse a third-party crate, or limit v1 to the official API?
2. Which private calls are allowed (minimal surface), and for what?
3. How are session, rate limit, stream resolution, decryption, key handling, quality and listen reporting designed?
4. How is each unverified detail closed before playback is enabled?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Own implementation in `deezly-provider-deezer`** | Provider crate using only the minimal surface, with our credential port, rate limiter, error mapping, in-memory decryption reader and listen reporting | Every guardrail is implemented and testable in our code; fits the provider contract (ADR 0006) and error model; synthetic fixtures and httpmock tests; no third-party daemon, no dependency on another project's choices | We own protocol drift when Deezer changes endpoints; key extraction needs maintenance; M3 live verification needed |
| B. Reuse an existing crate (for example deezerd 0.2.0, pleezer decrypt module) | Depend on third-party Deezer code | Less protocol code to write | Their surface, guardrails, error model, async runtime and release cadence are not ours; deezerd is a daemon/client pair; pleezer exposes decryption but no keys and not our stream model; license/maintenance/authority over the legal risk not verified at G1 |
| C. Official API only | Only `api.deezer.com` and approved flows | Compliant with developer terms | Full playback is forbidden without a written agreement; registrations are closed (2026-11-30); 30-second previews are Uncertain (S1 §III.3); fails O3/UC-01 |
| Minimal option: metadata and search only via public API, no playback | Read-only Deezer catalogue view | Low risk | Fails the primary product goal O3 (full Deezer playback); previews still Uncertain |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Guardrail control (R4, REQ-206–REQ-211) | 35 % | Each guardrail enforced by our own, testable code |
| C2 Requirement fit (full playback, library, quality, listen report) | 25 % | Delivers UC-01, REQ-206–REQ-210 |
| C3 Testability and error normalisation | 15 % | Mock/fixture tests, closed error set, no live CI |
| C4 Supply chain and maintenance | 15 % | License, maintenance, authority over protocol code |
| C5 Implementation effort | 10 % | Work to reach M3 |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (35 %) | 5 | 2 | 3 | 5 |
| C2 (25 %) | 5 | 3 | 2 | 1 |
| C3 (15 %) | 4 | 2 | 4 | 5 |
| C4 (15 %) | 4 | 2 | 5 | 5 |
| C5 (10 %) | 3 | 4 | 4 | 5 |
| **Weighted total** | **4.50** | **2.45** | **3.30** | **4.00** |

## Decision

Adopt **Option A: our own implementation in `deezly-provider-deezer`**, bound to the surface and rules below.

**Allowed surface (REQ-207; all endpoint details "to verify at M3")**

| Purpose | Call (prior art, to verify) | Rules |
|---|---|---|
| Session validation, account profile, plan | Gateway `gw-light.php`, user-data method | Called at sign-in and once at startup; never polled; plan must show a paid subscription |
| Account library (playlists, favourites) | Gateway library methods | The listener's own account only; no public or other users' data |
| Stream URL resolution | `media.deezer.com/v1/get_url` | Once per playback attempt; resolved URL held in memory only, never logged or persisted |
| Audio bytes | Ranged GET on the resolved CDN URL | Seek by aligned byte ranges; at most 2 requests in flight; bounded buffers; zero plaintext or ciphertext on disk |
| Listen reporting | Gateway method | One report per played track when the track qualifies (timing and threshold verified at M3); failure is logged and never blocks playback |
| Catalogue metadata, search | Public `api.deezer.com` where it works | No cookies; if unavailable, return `Unavailable` (fresh cache per ADR 0008 may be shown); **no private catalogue or search endpoint** |

Out of scope in v1, declared Unsupported: lyrics, radio/Flow/Mix, previews, podcasts, downloads/export, offline audio, any quality above entitlement, ad skipping. No endpoint outside this table is called; the httpmock contract test asserts the exact set of paths and methods used.

**Session and credential handling (ADR 0007)**

- ARL read through `CredentialStore` at sign-in validation and when the provider session is (re)opened; sent as the `arl` cookie on gateway and media calls over HTTPS (`native-tls`), never on public API calls, never in logs, error text or crash output (ADR 0010).
- `AuthExpired` on 401/403 or the provider's expired-session signal (verified at M3) → end the call, clear in-memory session, no retry, prompt sign-in (REQ-604).
- Paid-plan check at sign-in and before playback; free accounts or accounts without entitlement are refused for playback with a clear localised message (REQ-210). No ad skipping.

**Rate limiting**

- One token bucket per provider instance for gateway, media and public API calls: **sustained 1 request/s, burst 5**. These numbers are product policy, not Deezer quotas (Deezer publishes no accessible number).
- CDN byte-range reads are outside the bucket (they are stream bytes, not API calls) but limited to 2 in flight.
- HTTP 429 or 503 with `Retry-After`: wait the requested delay (capped at 30 s per ADR 0003) and retry within the ADR 0003 budget (3 attempts total for idempotent reads); no retry for auth errors. Backoff uses exponential delay with jitter; `rand` is used for jitter only, never for crypto.
- Timeouts: connect 5 s, total 20 s (ADR 0003).

**Quality and entitlement (REQ-307)**

- Declared list built from the account entitlement (field to verify at M3): Standard (MP3 128 kb/s), Better (MP3 320 kb/s), High Fidelity (FLAC; up to 24-bit/192 kHz when the plan, track and region provide it). Undeclared or unentitled qualities are not offered.
- Quality ids passed to the media call are verified at M3. If the chosen quality is refused for a track, the provider returns `Unavailable` with a clear message; **no silent downgrade** (R3).

**Runtime key retrieval and decryption**

- Key material is fetched lazily on the first playback of a session: the web player's public client bundle is downloaded over HTTPS (URL verified at M3) and key material is extracted by a matcher verified at M3, then checked against a **SHA-256 fingerprint** (sha2 0.11.3). Fingerprint mismatch, download failure or matcher miss → playback fails with `Unavailable` (reason code `KeyUnavailable`); the listener may enter the key for the current session only (REQ-208 "or supplied by the user").
- The key lives in memory as `SecretBytes` (ADR 0007), zeroized on drop, never persisted, logged, sent to any endpoint other than Deezer's own media decryption use, or written to fixtures. No key value, no key-like test constant and no key URL parameter appears in the repository or test data.
- Decryption is a streaming reader inside the provider: Blowfish-CBC (blowfish 0.10.0, cbc 0.2.1) over 2 KB blocks, every third block encrypted, fixed IV, cipher reset per block (prior art; exact indexing and byte layout verified at M3 with a synthetic fixture generated by our own test code). It decrypts only the bytes being consumed, in bounded chunks (≤ 64 KiB), and returns plaintext to the `AudioSource`; buffers that held key material or decrypted plaintext are zeroized on release where the type allows.
- Seek: the reader accepts a byte range, rounds it down to the stripe boundary (3 × 2 KiB = 6 KiB once verified), fetches the covering encrypted range, decrypts it and returns the requested slice; the audio crate (ADR 0005) drives seeking through `AudioSource::read_range`.
- Nothing in the audio crate, store, cache or UI knows about decryption or keys (ADR 0002, ADR 0005, ADR 0008).

**Listen reporting (REQ-210)**

- After a track starts playing and qualifies under Deezer's own rule (listened duration/threshold verified at M3), the provider sends one listen report for that playback session through the gateway; a repeated seek or pause does not duplicate it; a new play is a new session. Report failure is logged as a warning without identifiers and does not interrupt playback; there is no offline report queue and no retry after the track ends.

**Error mapping (ADR 0006)**

| Condition | Variant |
|---|---|
| Timeout, DNS, TLS, connection reset | `Network` |
| HTTP 401/403; expired-session body code; invalid ARL at sign-in | `AuthExpired` |
| HTTP 429/503 with rate limit signal | `RateLimited { retry_after }` |
| HTTP 404; region or entitlement refusal; key retrieval failure; track unavailable at chosen quality | `Unavailable` |
| Free account refusal; capability declared unsupported in §"Out of scope" | `Unsupported` |
| Malformed JSON, unexpected schema, corrupt or undecryptable stream | `InvalidContent` |

- A CDN 403/410 on a resolved URL (expired URL) triggers one re-resolution through the media call, then `Unavailable`; URL values are never included in error text.

**Notice and branding (REQ-211)**

- Onboarding before the first sign-in and the About screen show: "Deezly is an unofficial client. It is not affiliated with, endorsed by, or sponsored by Deezer. It plays music using your own paid Deezer account." Acknowledged once before sign-in. README and release notes repeat it.
- No Deezer logo, icon or font; album artwork is displayed from provider URLs without disk caching (ADR 0008). The public name before release must be neutral (G0 decision D3): the display name changes, the bundle identifier stays `app.deezly.music`.

**Tests and verification**

- CI: contract suite against httpmock 0.9.1 with synthetic fixtures: request set restricted to the allowed surface, rate limiter timing (paused tokio time), 429/`Retry-After`, 401/403 expiry, malformed JSON, 404/5xx, ranged-read stripe alignment, re-resolution after 403, listen report once per session, free-account refusal, quality list from entitlement, synthetic encrypted stream decrypted by the reader (fixture generated in test code with a synthetic key), redaction of ARL/key/URLs in logs and errors.
- **M3 gate before playback is enabled (with the maintainer's paid account, D2):** one dated record in `docs/verification/` closes each "to verify" item: gateway methods and parameters, media request/response, key location, matcher and fingerprint, decryption layout validated on a synthetic fixture and on one real track, listen-report call and timing, quality ids, entitlement fields, session-expiry signal, rate-limit responses. The record contains no secret (no ARL, no key, no signed URL). If any finding contradicts this ADR, work stops and the divergence is reported (R3, R12).
- The M3 manual check also records full playback, the unofficial notice on onboarding and About, and the absence of any download/export action.

**Legal and publication**

- This ADR records an accepted risk by dated maintainer decision; it does not make the interface authorised by Deezer (compliance §3.1). Account suspension, endpoint breakage and takedown risk are accepted (G0 report §4 R1, R2). Repository private; no public release before legal advice (Q-C6). Deezer may change or discontinue the interface at any time (S1 §VIII).

## Consequences

- Positive: all guardrails live in one testable crate; provider replaceable or removable behind the contract; no key, cookie or audio on disk; quality and entitlement respected; CI never touches the real service.
- Negative: protocol details are unverified until M3; key extraction and decryption are maintenance points; legal and account risks remain with the maintainer's decision.
- Accepted debt: exact endpoints, key retrieval and decryption details are fixed at M3 against the live service; rate numbers are policy to revisit; no Flow/Mix, lyrics or previews.

## Re-examination conditions

- Deezer changes its terms, blocks or removes the undocumented interface, or legal advice is negative: disable or remove the provider (the app stays useful with the local provider); record the decision.
- Key retrieval or fingerprint changes frequently, or the matcher becomes unreliable: revisit key handling (never by committing a key).
- Public API is shut down or restricted: catalogue metadata falls back to cache or is declared unavailable; private catalogue endpoints are not added without an ADR.
- The maintainer requires Mix/Flow, lyrics or previews: new ADR with a compliance review.
- M3 verification contradicts a guardrail assumption (for example required call outside the allowed surface): stop and report before continuing.

## Sources

- `docs/compliance/deezer.md` §3, §3.1, §4, §5, §6, §7 (Q-C1–Q-C6); terms of use last updated 2026-10-27 (re-verified 2026-12-27, §8)
- `docs/research/2026-12-27-deezer-unofficial-interface.md` (prior-art surface, quality tiers, guardrails, open questions)
- `docs/research/2026-12-27-audio-stack.md` §6–§7 (quality tiers, striped Blowfish-CBC prior art)
- `docs/research/2026-12-27-rust-dependencies.md` (crate versions, licenses, MSRV)
- `docs/research/2026-12-27-prototypes.md` (MD5 vector, synthetic Blowfish-CBC round-trip)
- `docs/g0/goal-clarification.md` §8 (decision D0); AGENT.md R4
