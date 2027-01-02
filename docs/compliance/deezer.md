# Deezer Developer Terms — Compliance Analysis

- Analysis date: 2026-12-26
- Revision: 2026-12-26 (decision D0) — unofficial Deezer provider accepted as a documented risk under amended AGENT.md R4; §3.1 and §6 revised, §7 extended
- Scope: capabilities considered for Deezly, a native macOS Deezer client (open source, no revenue model, unofficial)
- Related research notes: `docs/research/2026-12-26-deezer-api-status.md`
- Related requirements: `SPEC.md` (REQ-203, REQ-206), `AGENT.md` §7.C, R4

This document classifies each capability against Deezer's own published sources. It does not give legal advice. When a source is contradictory or inaccessible, the capability is classified conservatively.

## 1. Sources (all accessed 2026-12-26)

| Ref | Source | Date on page | URL |
|---|---|---|---|
| S1 | Terms of Use of Deezer for Developers | Last updated 27 October 2026 | https://developers.deezer.com/termsofuse |
| S2 | Deezer for developers — Guidelines (key features, content access rules, available tools, streaming URL privacy, local storage policy) | No date displayed | https://developers.deezer.com/guidelines |
| S3 | Deezer Logo Guidelines | No date displayed | https://developers.deezer.com/guidelines/logo |
| S4 | Deezer FAQs For Developers (support article 360011538897) | Updated 14 May 2025 | https://support.deezer.com/hc/en-gb/articles/360011538897-Deezer-FAQs-For-Developers |
| S5 | Deezer Community Manager reply: new API access creation disabled for individuals | Posted 19 October 2025 | https://en.deezercommunity.com/features-feedback-44/api-auth-impossible-80857 |
| S6 | Deezer Community Manager reply: developer platform and public API "under review" | Posted 19 December 2026 | https://en.deezercommunity.com/features-feedback-44/permission-to-use-deezer-30-second-previews-in-a-music-quiz-game-app-not-video-83699 |
| S7 | Deezer Community Manager reply: new application registrations not accepted | Posted 30 November 2026 | https://en.deezercommunity.com/features-feedback-44/request-for-permission-to-use-the-deezer-api-for-a-commercial-web-application-83619 |

Note: S5 and S7 were quoted through secondary extraction on 2026-12-26 (quotes recorded in `docs/research/2026-12-26-deezer-api-status.md`); their pages were not opened directly by the agent.

Secondary sources, used only to record claims that could not be confirmed:

- kellnerd/harmony issue #299, 2026-12-21: https://github.com/kellnerd/harmony/issues/299 — claims a January 2027 shutdown of `developers.deezer.com` and of unauthenticated `api.deezer.com` access, and quotes a banner on `developers.deezer.com/myapps`. Not confirmed by any Deezer source.
- Deezer Official Reddit reply: https://www.reddit.com/r/deezer/comments/1yprj8v/ — repeats the "reviewing the timeline and future approach" wording, no date.

Sources that could not be read:

- `https://developers.deezer.com/api`, `/api/oauth`, `/api/permissions` require a Deezer login for anonymous readers; full reference documentation, the complete OAuth scope list and numeric quotas are therefore not verified in this session.
- `https://developers.deezer.com/myapps` closure banner is reported by secondary sources only.

## 2. Re-verification of the initial findings in AGENT.md §7.C

| Initial finding (AGENT.md §7.C) | Status | Evidence |
|---|---|---|
| Developer terms updated 27 October 2026 | Confirmed | S1 header: "Last updated: 27 October 2026" |
| Access reserved to approved developers | Confirmed | S1 §I ("reserved to Developers who have been expressly selected and approved by DEEZER"), §II(a)–(b) (selective basis, discretionary approval) |
| Private, non-commercial use | Confirmed | S1 §II(d), §III.1 ("limited to the private, personal and non-commercial purpose(s) described and approved"); no revenue directly or indirectly |
| Sound recordings outside the Deezer widget forbidden | Confirmed | S1 §III.3: user access to sound recordings "whether excerpts or full-length" is "only authorised through the Deezer Widget, to the exclusion of any other use or access" |
| On-demand streaming service forbidden | Confirmed | S1 §III.5 |
| Local copies forbidden | Confirmed | S1 §III.4 (no local copy, no Content database); S2 "Local Storage/Offline Storage of audio data is strictly forbidden" |
| Reverse engineering forbidden | Confirmed | S1 §III.10; §V (DRM circumvention) |
| Public API gives 30-second previews only | Confirmed in guidance, contradicted by the binding Terms | S2: API row "30s. extract"; "no audio streaming available except 30s extracts"; S4: previews "because of legal reasons". But S1 §III.3 limits excerpts to the widget. Classified as Uncertain below. |
| Full playback requires a partner agreement and dedicated SDKs | Partly confirmed | S1 §III opens with "Unless otherwise expressly agreed in writing"; S4: "There is no paid API, but if you'd like to partner with Deezer…", whitelisting "not possible, unless there is a commercial agreement", Native SDK "deprecated and Deezer no longer supports it". No partner SDK is publicly documented. |
| Creation of new applications closed (November 2026) | Confirmed and corrected | Disabled for individuals since 19 October 2025 (S5); "not accepting new application registrations for API access" on 30 November 2026 (S7). No formal announcement found; `/myapps` banner unverified. |
| Unauthenticated `api.deezer.com` shutdown reported for January 2027 | Not confirmed | S6 (19 December 2026) states only that Deezer "is currently reviewing the timeline and future approach regarding access to its developer platform and public API"; no date, no shutdown scope. Claim originates from secondary sources. Treat as unconfirmed; API availability is uncertain. |
| Sources: termsofuse, guidelines, support FAQ, developer forum, harmony#299 | Confirmed with limits | FAQ and forum statements verified; `/api` reference pages login-gated; harmony#299 is secondary. |

Additional findings not listed in AGENT.md §7.C:

- S1 §III.2 forbids combining "any Content with visual or audiovisual images". The scope of this clause for album artwork shown in a player is not clear and needs confirmation.
- S1 §III.7 forbids radio webcasting; §III.6 forbids games or separate businesses based on sound recordings.
- S1 §III.8 forbids any use of Content for artificial intelligence or large language models, and text or data mining.
- S1 §III.11 obliges the developer to inform users of the applicable conditions of use, including the private, non-commercial restriction on streaming.
- S1 §II(c) requires developer credentials to be kept strictly confidential.
- S4: storing artist and track names locally without audio is allowed ("Yes, it is possible"); storing Deezer images as cache is forbidden ("No, images are not allowed to be stored for legal reasons").
- S4 and S1 §II(d), §II(g): a query quota exists; the numeric limit is not published on any accessible page. Community reports of 50 requests per 5 seconds are not verified.
- S3: "Each application using Deezer API/SDKs must have to include a clearly visible Deezer Logo." This conflicts with a non-affiliated product identity unless an approved app uses the API under Deezer's own guidelines.
- S1 §II(f), §VI: use of Deezer trademarks is governed by the guidelines at https://deezerbrand.com/ and must not suggest endorsement or association without written consent.

## 3. Capability classification

Classification: **Authorized and documented** (allowed by the sources, conditions stated), **Authorized to confirm** (appears allowed; a condition or a detail is not verified), **Uncertain** (sources conflict or are silent), **Forbidden** (prohibited by the terms).

| Capability | Classification | Basis and conditions |
|---|---|---|
| Catalogue metadata (album, artist, track, search, chart, editorial, playlist, radio metadata) | Authorized and documented | S1 §II(d) lists the content categories; requires an approved developer account, private non-commercial use, and quota compliance. Registrations are currently closed (S5, S7). |
| Minimal local cache of artist and track names for app operation | Authorized to confirm | S4 allows local storage of names without audio; S1 §III.4 forbids extracting Content into a separate database. Limit to an operational cache, not a catalogue database. |
| Display of cover images from provider URLs (no local persistence) | Authorized to confirm | Images are served by the API; S4 forbids storing Deezer images as cache. Display only; no disk cache. |
| 30-second preview playback via the API | Uncertain | S2 and S4 describe 30-second extracts returned by the API; S1 §III.3 (binding Terms, 27 October 2026) limits all sound recordings, excerpts included, to the Deezer Widget. Do not implement without written confirmation from Deezer. |
| Full-track playback | Forbidden without written agreement | S1 §III.3 and §III.5; S4: no paid API, whitelisting only under a commercial agreement; Native SDK deprecated. Only possible under a separate written agreement. |
| Deezer Widget / Plugins integration (web player) | Authorized to confirm | S1 §II(h), S2: allowed for approved apps that implement the required features (My Music, Mixes, Search) and the logo guidelines (S3). Technical feasibility in a native macOS app not verified. |
| OAuth sign-in and account data (`basic_access`, `email`) | Authorized to confirm | S4 documents `connect.deezer.com/oauth/auth.php?app_id=…&redirect_uri=…&perms=basic_access,email`; S1 §II(c) requires confidential credentials; no PKCE or public-client flow documented; full scope list not verified. Requires an approved app. |
| Playlist and favourite writes on the user's account | Authorized to confirm | S4 references the `manage_library` permission and `POST /user/me/playlists`; other scopes (e.g. `offline_access`, `delete_library`, `listening_history`) not verified because the reference is login-gated. |
| Lyrics | Uncertain | Not listed among API content categories in S1 §II(d); no accessible source documents a lyrics capability. Treat as unsupported. |
| Audio quality selection | Uncertain | S2 documents only 30-second extracts through the API and full tracks in a Premium widget context; no audio quality options are documented in accessible sources. |
| Local audio cache / offline storage | Forbidden | S2: "Local Storage/Offline Storage of audio data is strictly forbidden"; S1 §III.4. |
| Audio download or export | Forbidden | S1 §III.4; S2 streaming URL privacy; S1 §V. |
| Local database of Deezer Content | Forbidden | S1 §III.4. |
| Radio webcasting / continuous radio audio | Forbidden | S1 §III.7; radio metadata as a content category is covered by the metadata row. |
| Combining Content with visual or audiovisual images | Forbidden (scope ambiguous) | S1 §III.2; clarification needed for album artwork in a player UI. |
| AI training / text and data mining | Forbidden | S1 §III.8. |
| Private endpoints, key extraction, reverse engineering, DRM or quota circumvention | Forbidden | S1 §III.10, §V; AGENT.md R4 (exception and guardrails in §3.1 and §6 after decision D0). |

### 3.1 Unofficial Deezer provider — classifications under maintainer decision D0 (2026-12-26)

On 2026-12-26 the maintainer answered decision D0 with Option 2 and approved amending AGENT.md R4 and §7.C (decision record: `docs/g0/goal-clarification.md` §8). The capabilities below remain **Forbidden by Deezer's terms**. They are recorded as **Forbidden by Deezer terms — accepted risk by dated maintainer decision**. This is not an authorisation from Deezer.

| Capability (unofficial provider) | Classification | Basis and guardrails |
|---|---|---|
| Sign-in and session with the listener's own ARL session cookie | Forbidden by terms — accepted risk | No approved developer account (S1 §I–§II, S4 OAuth). Session stored only in the macOS Keychain, never logged (REQ-208, REQ-601). |
| Account data (playlists, favourites, profile) through the undocumented web gateway | Forbidden by terms — accepted risk | S1 §III.1 private non-commercial use; §III.4 no Content database (only the user's own account data is shown). Minimal private surface (REQ-207). |
| Full-track playback through encrypted media URLs and in-memory decryption | Forbidden by terms — accepted risk | S1 §III.3 (recordings only through the widget), §III.5 (no on-demand streaming), §III.10 (no reverse engineering), §V (no DRM circumvention). Own paid subscription only; audio in memory only; no download, export, or disk cache (REQ-209, REQ-210). The legal status of stream decryption is not settled. |
| Listen reporting to Deezer for played tracks | Required by product guardrail | Sent as the web player does, so plays are reported as from an official client (REQ-210). |
| Mix/Flow and other account features through the web gateway | Forbidden by terms — accepted risk, capability to verify | Allowed only if covered by the same decision and the minimal surface of REQ-207; otherwise declared unsupported. |
| Audio quality above subscription entitlement, ad skipping | Forbidden | Not implemented (REQ-210). |
| Catalogue metadata and search through public `api.deezer.com` | Uncertain | Secondary tests (2026-12-21) report unauthenticated reads working; not a sanctioned surface for a third-party app and not covered by decision D0. Used where it works, without cookies; if unavailable, the provider returns `Unavailable` (fresh cached metadata may be shown) and never falls back to a private catalogue endpoint (ADR 0015, G1). |

## 4. Status of the Deezer developer platform and public API at session date

- New application registrations are closed (S7, 30 November 2026); creation of new API access for individuals was disabled on 19 October 2025 (S5).
- On 19 December 2026, Deezer stated that it is "currently reviewing the timeline and future approach regarding access to its developer platform and public API" and that the regular listener service is not affected (S6).
- The claimed January 2027 shutdown of the portal and of unauthenticated API access is not confirmed by any Deezer page, status entry, or announcement found on 2026-12-26. The live staff reply contains no date.
- Consequence: the unauthenticated API may continue to respond (secondary tests), but Deezly must not depend on it. Any Deezer integration requires an approved account and is subject to change without notice (S1 §VIII: Deezer may modify or discontinue the Services at any time).

## 5. Authentication in an open-source client

- S1 §II(c) requires Developer credentials to remain confidential and forbids sharing or transferring them. A shared client secret cannot be shipped in an open-source binary.
- The documented login flow (S4) uses a Deezer `app_id` and redirect URI; token exchange documentation (`/api/oauth`) is login-gated. No PKCE or public-client flow was found in accessible sources. Not verified: whether Deezer supports a public-client flow without a secret.
- An approved application belongs to the developer account holder. Deezly can therefore offer a Deezer provider only in a "bring your own approved credentials" mode, with credentials stored in the macOS Keychain, or remain without a Deezer sign-in. A server intermediary that holds a secret is out of scope and would need an explicit decision (AGENT.md §7.C).

## 6. Rules adopted for Deezly (revision 2026-12-26 after decision D0)

Decision D0 (2026-12-26, `docs/g0/goal-clarification.md` §8): the maintainer amended AGENT.md §1, R4, and §7.C to allow the Deezer provider to use Deezer's undocumented web-player interface under guardrails. Rules 1–4 of the first version (provider disabled by default; previews and full playback unimplemented; no private interface) are superseded for the Deezer provider by the following rules; the private-interface prohibition still applies to every other provider.

1. The Deezer provider is the primary provider and is unofficial; AGENT.md R4 exception and SPEC REQ-206 to REQ-211 apply.
2. The session cookie (ARL) is stored only in the macOS Keychain and never logged; the decryption key is obtained at runtime from Deezer's web player, never hard-coded, persisted, or committed.
3. No audio is written to disk; no download or export exists; decrypted audio lives in memory only; no catalogue database is built; cover images are not cached on disk.
4. Private interface calls are limited to the minimal surface of REQ-207; catalogue uses the public API where it works; rate limiting is active; listen reports are sent for played tracks.
5. Paid accounts only; playback is limited to the subscription entitlement; no ad skipping; no quality above entitlement.
6. Unsupported or unattempted capabilities are declared unsupported; the interface stays coherent without them.
7. Branding: no Deezer logo or trademark outside Deezer's guidelines; public name Deezly (ADR 0017; brand and trademark risk accepted; see §10); prominent "unofficial, not affiliated with Deezer" notice.
8. Any other provider follows the original rule: only capabilities authorised in writing; no private endpoint, key extraction, reverse engineering, DRM or quota circumvention.
9. This analysis is re-verified at G1 and whenever Deezer changes its terms or interface. The latest Terms are binding from publication (S1).

## 7. Open compliance questions

- Q-C1: Does S1 §III.3 (recordings only through the widget) override the 30-second previews described in S2/S4 for an approved API application? Written confirmation from Deezer is required.
- Q-C2: What is the scope of S1 §III.2 ("No combination with visual or audiovisual content") for album artwork and user-interface graphics?
- Q-C3: The working name "Deezly" is derived from "Deezer". S1 §III.1 and §XI prohibit association or implied partnership with third-party brands without consent, and §VI protects the Deezer trademark. Renaming before any public announcement is recommended. Status 2026-12-27: the maintainer kept "Deezly" as the public product name; brand and trademark risk accepted by dated decision (ADR 0017, §10).
- Q-C4: Does Deezer offer an OAuth public-client flow (PKCE) for native apps? Not verified; reference docs are login-gated.
- Q-C5: What are the numeric API quotas? Not verified; the linked page is login-gated.
- Q-C6: Legal review of stream decryption and of a public repository for the unofficial provider: recommended before any public release (decision D0 risk note). Status 2026-12-27: not obtained; the repository is public without prior legal review by dated maintainer decision (ADR 0016, §9).

## 8. Addendum — G1 re-verification (2026-12-27)

Re-checked on 2026-12-27 before submitting the G1 dossier, to confirm that the classifications above still rest on current primary pages.

| Source | Check on 2026-12-27 | Result |
|---|---|---|
| https://developers.deezer.com/termsofuse | HTTP 200, page read | "Last updated: 27 October 2026" unchanged; §III.3 (recordings only through the Deezer Widget), §III.4 (no local copies or Content database), §III.5, §III.10 and §V unchanged as cited in §1–§3 |
| Deezer developer FAQ | HTTP 200 | Still available; no change to the 30-second preview and partner SDK statements cited in §2 |
| Deezer Help "Audio Quality" | HTTP 200 | Tiers confirmed: Standard 128 kb/s MP3, Better 320 kb/s MP3, High Fidelity 1411 kb/s FLAC (page updated 2026-07-28) |
| Deezer Help "HiFi" | Consulted through `docs/research/2026-12-27-audio-stack.md` §6 | Web player listed among HiFi-capable clients; up to 24-bit/192 kHz FLAC for eligible paid subscribers since 2026-10-14 (page updated 2026-10-14) |

- No classification changed: the undocumented web-player capabilities remain **Forbidden by Deezer terms — accepted risk by dated maintainer decision D0** (§3.1); rules 1–9 of §6 apply unchanged.
- No live request was sent to Deezer during G1 (no ARL, key or account was used). The exact private-interface behaviour stays "to verify at M3" (`docs/research/2026-12-27-deezer-unofficial-interface.md` §5; ADR 0015).
- The interface, runtime key retrieval and in-memory stream decryption are bounded by ADR 0015; legal review (Q-C6) was still required before any public release at that date (superseded by §9 and ADR 0016).
- Editorial alignment (2026-12-27): the §3.1 row for public `api.deezer.com` no longer mentions a "fallback to the account gateway"; ADR 0015 limits the private surface and forbids private catalogue endpoints. The classification stays Uncertain, and SPEC 0.2 §6 labels the Deezer catalogue and search rows as public-API-Uncertain, not as D0 accepted risk.

## 9. Addendum — repository visibility decision (2026-12-27)

- Q-C6 remains **not obtained**: on 2026-12-27 the maintainer stated that they have no legal advice and decided to make the repository public immediately (ADR 0016).
- ADR 0016 records the dated accepted-risk decision. The §8 statement that legal review is required before any public release is superseded for repository visibility: the repository may be public without legal review, under the opening conditions of ADR 0016 (AGENT.md §8.4 open-source files, neutral public name, full-history secret scan; the public-name condition is superseded by §10 and ADR 0017).
- No classification changed: the undocumented web-player capabilities remain **Forbidden by Deezer terms — accepted risk by dated maintainer decision D0** (§3.1); rules 1–9 of §6 apply unchanged. Public binary release remains governed by ADR 0013.

## 10. Addendum — public product name (2026-12-27)

- Q-C3 is answered by maintainer decision: "Deezly" is the public product name (ADR 0017). The maintainer was informed of the brand and trademark risk and accepted it; no trademark search or legal advice was done.
- This addendum supersedes the "neutral public name" wording of §6 rule 7 and §9 for the product name.
- Guardrails unchanged: prominent unofficial, non-affiliated notice; no Deezer logo, icon or font; no implied affiliation. The bundle identifier stays `app.deezly.music`. Q-C3 stays documented as an accepted brand risk.

## 11. Addendum — M3 live verification of the unofficial surface (2026-12-31)

- On 2026-12-31 the maintainer ran the isolated probe `spikes/deezer-probe/` in their own terminal on the reference Mac with their own paid Deezer account under decision M3-R2: first read-only, then `--allow-writes`. Both runs ended `RESULT | PASS` with `failures=0` and `findings=0` (read-only gaps=4 including the skipped writes; `--allow-writes` gaps=2). Evidence: `docs/verification/m3-live-check.md`; verified protocol facts: `docs/research/2026-12-30-deezer-live-verification.md`. No ARL, token, signed URL, user id, e-mail, title or key appears in the records.
- **Verified minimal private surface (REQ-207)** — only these private calls were made live:
  - Gateway `https://www.deezer.com/ajax/gw-light.php`: `deezer.getUserData` (bootstrap `api_token=null`; authenticated call with ARL plus in-memory gateway session cookies; anonymous call without cookie for the expiry signal), `deezer.pageProfile` (tabs `playlists` and `artists`), `playlist.getSongs` (loved tracks), `song.getData`; bounded writes only with M3-R2 approval: `playlist.create`, `playlist.update`, `playlist.addSongs`, `playlist.getSongs`, `playlist.deleteSongs`, `playlist.delete` on one temporary private playlist, `favorite_song.add` / `favorite_song.remove` on one known track with prior state restored, and one `log.listen` transition. No other gateway method was called.
  - Media endpoint `https://media.deezer.com/v1/get_url` for `MP3_128`, `MP3_320` and `FLAC` (`FULL`, `BF_CBC_STRIPE`); resolved sources on HTTPS `dzcdn.net` subdomains (`cdnt-stream.dzcdn.net` and `f-cdnt-stream.dzcdn.net` observed); ranged GETs without cookie (`206`, matching `Content-Range`, 128 KiB prefix and 6 KiB seek range).
- **Public support calls (outside the private surface)**: public `https://api.deezer.com` track and search without cookies; public web-player bundle on `cdn-files.dzcdn.net` for runtime key extraction (only the public SHA-256 fingerprint is recorded).
- **Guardrails observed**: ARL stored and loaded only through `KeychainCredentialStore` (service `app.deezly.music.credentials`, account `deezer.session_cookie`), deleted and confirmed absent after exit in both runs; no secret, token, signed URL or key byte in the transcripts; HTTPS only, 1 request/s sustained with burst 5 for non-CDN calls; sequential bounded CDN ranged reads; account writes bounded to the M3-R2 scope, temporary playlist absent after delete, favourite prior state restored and verified; one listen report sent; no 429/503 provoked.
- **Gaps recorded, not waived**: `rate_limit.responses` (HTTP 429/503 not provoked under the guardrail); `listen.threshold` (server qualification threshold not observable from one transition report); the read-only run skipped the write checks by design, and all passed in the `--allow-writes` run. The probe decoded a 128 KiB FLAC prefix, not a complete track; complete-track in-memory decryption belongs to the provider playback path (M3 increment 5, M3-R1). The live expiry signal observed was the anonymous zero user id without an error envelope; explicit auth-error codes and free-plan refusal are covered by synthetic provider tests.
- **Classifications unchanged**: the undocumented web-player capabilities remain **Forbidden by Deezer terms — accepted risk by dated maintainer decision D0** (§3.1); rules 1–9 of §6 apply unchanged. Public `api.deezer.com` remains **Uncertain** (§3.1) and answered live on 2026-12-31 without cookies; no private catalogue fallback was added. Legal review Q-C6 status is unchanged; no new capability or endpoint was added.
- **Criterion 3 evidence**: the minimal private surface is documented and verified, the accepted-risk decision remains dated 2026-12-26, and this addendum records the live verification without any secret.
- **M3 close-out note (2027-01-01, updated after M3-R6)**: no new private endpoint or capability was added after the 2026-12-31 live gate; the classifications above are unchanged. A read-only probe mode (`--full-track`) was added to fetch the complete track in bounded CDN ranges and decrypt/decode it in memory for the M3-R1 complete-track evidence; its dated paid-account live run **passed on 2027-01-01** under decision M3-R6 (`RESULT | PASS | failures=0 findings=0 gaps=4`, no `FINDING`; complete FLAC track 25,275,843 bytes fetched in 96 sequential 256 KiB CDN ranges on the same verified hosts, decrypted in memory and strictly decoded with `full_decode=ok strict_eof=true`; Keychain item deleted and absent after exit; no secret, token, signed URL, user id, title or audio in the transcript). Only the already-classified public API, documented gateway, media endpoint and CDN hosts were contacted; no write was made in this run (the three write checks were skipped without `--allow-writes`). App wiring, target-restricted logging and the storage-layer evidence add no network destination and write no audio. The dated record is in `docs/verification/m3-live-check.md` §7; remaining open points (M3-D7: `playlist.update` `title` live-unverified, `listen.threshold` not observable from one report, `rate_limit.responses` not provoked) are tracked in `docs/verification/m3-report.md`. Post-note (2027-01-02): the maintainer closed M3 by decision M3-R7 with these open points accepted; the M4 plan (audio pipeline, interface, macOS integration, metadata cache) carries them and awaits validation before any M4 code; no new private endpoint or capability is planned or added.
