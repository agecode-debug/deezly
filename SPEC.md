# SPEC.md — Deezly

- Version: 0.1.1 (G0, revised)
- Date: 2026-12-26
- Status: Draft for G0 validation (AGENT.md §3.2, §12). Revised after maintainer decision D0 of 2026-12-26 (Option 2: amend AGENT.md; unofficial Deezer client under guardrails, `docs/g0/goal-clarification.md` §8). Version 0.1 remains the first issue of the same day.
- Changes: any change to this document passes through a gate or an ADR (AGENT.md §4). Version 0.2 is planned at G1 with consolidated capability matrix, quantified non-functional budgets, and target architecture.
- Provider capability matrix: §6 (single location).

## 1. Purpose and scope

Deezly is a native remake of the Deezer desktop client for macOS, written in Rust. It is an **unofficial** client: the Deezer provider plays the listener's own catalogue with the listener's own paid subscription through Deezer's undocumented web-player interface, under the guardrails of AGENT.md R4 and REQ-206 to REQ-211. The core is provider-agnostic from the start; legal sources (local library, OpenSubsonic/Subsonic) are secondary providers and fallbacks. Version 1 targets macOS, with Apple Silicon first. The product is open source and has no revenue model.

## 2. Objectives and non-objectives

### Objectives

- O1 — Native macOS application with a Rust core; UI technology fixed by a G1 ADR.
- O2 — Provider-agnostic domain core and capability model; adding or removing a provider touches only its module and registration.
- O3 — Full Deezer playback (catalogue, search, playlists, favourites, queue, playback) for the signed-in listener's own paid subscription — the primary product goal.
- O4 — Guardrails by construction: session cookie only in the Keychain; no secret or key in the repository; decryption key obtained at runtime; audio only in memory; no download or export; listen reports; rate limiting; paid accounts only; unofficial notice; neutral public name (AGENT.md R4; REQ-206 to REQ-211).
- O5 — macOS quality: menus, shortcuts, Now Playing and media keys, dark/light mode, accessibility, French and English.
- O6 — Engineering showcase: traceable requirements, ADRs with sources, automated checks in CI, dated manual verification, measured budgets, explicit decision and risks.
- O7 — Legal secondary providers (local library, OpenSubsonic/Subsonic) available through the same provider contract as fallback.

### Non-objectives

- N1 — No ad skipping, no quality above subscription entitlement, no free-account circumvention; Deezer playback requires a paid account.
- N2 — No audio written to disk, no download or export, no local copies of streamed content.
- N3 — No telemetry, advertising, remote error reporting by default, own accounts, or server component; no revenue model.
- N4 — No Windows, Linux, or mobile targets in v1; no cloud backend.
- N5 — No Deezer affiliation, Deezer logo, or brand misuse; neutral public name before release; prominent "unofficial, not affiliated with Deezer" notice.
- N6 — No lyrics scraping and no social features in v1.
- N7 — No circumvention beyond the single dated Deezer exception (AGENT.md R4); for every other provider, only capabilities authorised by its terms in writing.

## 3. Users and use cases

- U1 — Deezer subscriber on macOS (paid account).
- U2 — Listener with own music files (local library).
- U3 — Listener with a self-hosted music server (OpenSubsonic/Subsonic).
- U4 — Developer adding a provider or reviewing the repository.

- UC-01 — Sign in with the listener's own paid Deezer account (session stored in Keychain) and play full tracks from catalogue, search, playlists, and favourites.
- UC-02 — Control the queue: add, remove, reorder, shuffle, repeat; seek and skip.
- UC-03 — Create and edit playlists and favourites on the listener's own Deezer account.
- UC-04 — Play the local library or an OpenSubsonic/Subsonic server as secondary sources, including offline for local files.
- UC-05 — Keep listening across output-device changes (headphones, Bluetooth, AirPlay), sleep/wake, and network loss.
- UC-06 — Control playback from menus, keyboard, media keys, and VoiceOver.
- UC-07 — Add a new provider by creating its module and registration only.
- UC-08 — Sign out: session and account-scoped data are deleted from the app and the Keychain.

## 4. Glossary

- **Provider**: a source of music metadata and/or audio (Deezer, local library, server).
- **Deezer unofficial provider**: the primary provider; uses the public API where it works and Deezer's undocumented web-player interface for the listener's own account.
- **ARL / session cookie**: the session credential of a signed-in deezer.com account; treated as a secret.
- **Guardrails**: the binding product constraints of REQ-206 to REQ-211 (Keychain only, runtime key retrieval, in-memory audio, listen reports, rate limiting, paid accounts only, unofficial notice).
- **Capability**: a named function a provider declares as supported, unsupported, or conditional.
- **Domain core**: models and logic for library, queue, search, playlists, playback state; independent of any provider and any UI framework.
- **Contract test suite**: shared automated tests that every provider implementation must pass.

## 5. Functional requirements

Verification methods: **U** = automated unit test; **P** = property test; **I** = automated integration or contract test (local mock server, recorded fixtures, no real network or credentials in CI); **F** = fault-injection test; **M** = dated manual checklist in `docs/verification/`; **R** = review or static check; **X** = measurement protocol in `docs/verification/`. Concrete test identifiers are added from M1; the traceability table required by AGENT.md §10.1 is maintained from M2.

### 5.1 Core and architecture

- **REQ-101** — Deezly is a native macOS application whose core domain is implemented in Rust. UI technology and any language bridge are fixed by G1 ADRs. *Verification: R (architecture review), build produces a native macOS application bundle.*
- **REQ-102** — The domain core depends on no concrete provider. Adding or removing a provider changes only its module and its registration. *Verification: R, I (a test provider is added without changes outside its module and registration).*
- **REQ-103** — The presentation layer references no concrete provider; it reads the provider's declared capabilities from the domain. *Verification: R (static dependency check).*
- **REQ-104** — Provider errors are normalised into a closed set: network, authentication or session expired, quota or rate limited, unavailable or not found, unsupported by provider, invalid content. The original cause is preserved in the error chain to the application boundary. *Verification: U (mapping of each variant and cause preservation).*
- **REQ-105** — Every provider declares capabilities from a fixed set: catalogue metadata, search, full playback, previews, playlists, favourites, lyrics, audio quality options, radio, pagination, rate budget, authentication. *Verification: U (capability model and presentation logic).*
- **REQ-106** — When a provider lacks a capability, the app hides or disables the related action and explains why. No crash; no provider-specific conditionals in the interface. *Verification: U (presentation logic), M.*

### 5.2 Provider contract and sources

- **REQ-201** — A fictitious or local test provider exists for development and tests and passes the shared contract test suite. CI never contacts a real provider network. *Verification: I.*
- **REQ-202** — Every provider implementation passes the same shared contract test suite. *Verification: I (run for each provider in CI).*
- **REQ-203** — A provider declares a capability unsupported when its documented terms do not authorise it in writing and no dated maintainer exception covers it. For every provider other than Deezer, no implementation uses private or undocumented endpoints, extracts keys, bypasses quotas or DRM, or reverse-engineers a service. The Deezer provider is the sole exception, governed by AGENT.md R4 and REQ-206 to REQ-211. *Verification: R (compliance review against `docs/compliance/` and `docs/research/`).*
- **REQ-204** — The local library provider (secondary source) indexes user-selected files or folders, reads metadata from file tags, and plays the local files without network access. Supported formats are fixed by a G1 ADR. *Verification: I (fixtures), M (offline playback).*
- **REQ-205** — The Deezer provider authenticates the listener with their own Deezer session (ARL cookie or Deezer's web sign-in); the session is stored only in the macOS Keychain as required by REQ-601. Every other provider requiring sign-in uses only a flow documented by that provider for third-party applications. No client secret or application key is embedded for any provider. *Verification: R, M (sign-in checklist).*
- **REQ-206** — The Deezer provider is the primary provider. It implements catalogue metadata, search, playlists, favourites, and full-track playback for the signed-in listener's own paid subscription through Deezer's undocumented web-player interface under AGENT.md R4 and `docs/compliance/deezer.md` §3.1 and §6. It plays only what the subscription entitles. *Verification: R (compliance note), I (contract tests against local mock or fixtures), M.*
- **REQ-207** — The undocumented interface surface stays minimal: private web-player calls are limited to sign-in and session, the listener's own account library (playlists, favourites), stream URL retrieval, and listen reporting; catalogue metadata and search use the public API where it works; requests are rate-limited. *Verification: I (mock records allowed request set; rate limiter test), R.*
- **REQ-208** — No secret is committed to the repository. The session cookie lives only in the Keychain (REQ-601). The stream decryption key is obtained at runtime from Deezer's web player (or supplied by the user), and is never hard-coded, persisted, or logged. CI runs a secret scan. *Verification: R (CI secret scan), U (redaction and no persistence).*
- **REQ-209** — Deezer audio is decrypted and decoded in memory only; it is never written to disk; the application has no download or export feature. *Verification: U or I (storage-layer tests), R, M.*
- **REQ-210** — Listen reports are sent to Deezer for played tracks, as the web player does. Playback requires a paid account and stays within the subscription entitlement (no ad skipping, no quality above entitlement); free accounts are refused for playback. *Verification: I (mock captures the listen report), U (entitlement checks), M.*
- **REQ-211** — The application shows a prominent "unofficial, not affiliated with Deezer" notice (onboarding and about screen), uses a neutral public product name before public release, and uses no Deezer logo or trademark outside Deezer's guidelines. *Verification: M, R.*

### 5.3 Playback

- **REQ-301** — The user can play, pause, resume, seek, skip to next or previous, and stop a track from the active source. *Verification: U (playback state machine), M.*
- **REQ-302** — Queue: add, remove, reorder, clear, shuffle toggle, repeat mode (off, all, one). Invariants: no track lost or duplicated by queue operations; current track stays consistent with the queue. *Verification: P.*
- **REQ-303** — Playback commands never block the interface. A track change, seek, or cancel stops pending work and starts new work. No active polling loop. *Verification: U or I (cancellation and concurrency tests), M (responsiveness), R.*
- **REQ-304** — Audio output changes (default device change, headphones disconnect, Bluetooth or AirPlay switch) never crash the app and leave playback in a defined state. *Verification: M (dated, with machine and macOS version).*
- **REQ-305** — After sleep/wake or network loss, playback resumes or shows a clear error with a manual retry; retries are bounded with backoff. *Verification: F (timeout, reset), M.*
- **REQ-306** — Now Playing information and hardware media keys control the app. *Verification: M.*
- **REQ-307** — When the provider declares several audio qualities, the user selects among them; undeclared or unentitled options are hidden. *Verification: U (presentation logic).*

### 5.4 Library, search, playlists

- **REQ-401** — The user searches the active source. Results paginate; loading the next page, empty results, and errors are handled. *Verification: I (fixture pages), U (state logic).*
- **REQ-402** — The user browses the catalogue entities a provider exposes (artist, album, playlist) through the metadata capability. *Verification: I, M.*
- **REQ-403** — Local playlists: create, rename, delete, add, remove, reorder tracks; stored locally. *Verification: U, I (persistence).*
- **REQ-404** — Favourites for tracks, albums, and artists where the provider supports them; local favourites for local files. *Verification: U, I.*
- **REQ-405** — Queue and playback position are restored at next launch, or explicitly reset when content is no longer available. *Verification: U, M.*

### 5.5 Persistence and cache

- **REQ-501** — Local data is stored in the user's Application Support directory. The schema is versioned. A corrupt or unreadable store is detected and quarantined with an error message, without crash and without losing unrelated files. *Verification: F (truncated or corrupt store).*
- **REQ-502** — Audio from streaming providers is never written to disk; it stays in memory only (REQ-209). Local library files are the only audio files on disk and are read-only. *Verification: U or I (storage layer), R.*
- **REQ-503** — Metadata cache obeys each provider's terms and can be purged from the preferences window; purge removes it from disk. *Verification: U, M.*
- **REQ-504** — A full disk or write failure surfaces an error and does not crash or corrupt existing data. *Verification: F.*

### 5.6 Security and privacy

- **REQ-601** — Credentials and tokens, including the Deezer session cookie, are stored only in the macOS Keychain through a testable abstraction. Never in plaintext preferences, logs, or crash reports. Sign-out deletes all stored credentials and account-scoped data for that provider. *Verification: U (fake Keychain), M (Keychain checklist).*
- **REQ-602** — Logs redact secrets and personal data by construction. Verbose logging is off by default in release builds. *Verification: U (redaction), R.*
- **REQ-603** — No telemetry, no remote error reporting, no ads. The app sends network traffic only to providers the user enabled. *Verification: M (network capture checklist), R.*
- **REQ-604** — Expired or revoked credentials end the failed operation and request sign-in again; no retry loop. *Verification: F (expired session, HTTP 401/403).*
- **REQ-605** — The app requests only minimal macOS entitlements, requires no administrator privileges, runs no hidden shell scripts, and never disables system protections. *Verification: R (entitlements and signature inspection).*

### 5.7 macOS experience

- **REQ-701** — Complete menu bar (Application, File, Edit, View, Playback, Window, Help), shortcuts visible in menus, and a Preferences window. *Verification: M, R.*
- **REQ-702** — Appearance follows the system light or dark mode; contrast meets accessibility checks; state is never conveyed by colour alone. *Verification: M (accessibility checklist), R.*
- **REQ-703** — Full keyboard navigation with visible focus, logical focus order, and VoiceOver labels and hints for every control. *Verification: M (VoiceOver and keyboard checklist).*
- **REQ-704** — Animations respect Reduce Motion; motion targets smooth display at 60 Hz and 120 Hz within the budget fixed at G1. *Verification: X.*
- **REQ-705** — User interface available in French and English; all user-visible strings live in localization resources. *Verification: R or static check (no missing keys in either locale).*
- **REQ-706** — Window restores size and position, supports full screen and a minimum size, and shows no clipped content at minimum size. *Verification: M.*

### 5.8 Quality and repository

- **REQ-801** — CI on a macOS arm64 runner runs on each push and pull request: format check, Clippy with warnings denied, tests, documentation build, dependency license allowlist, vulnerability audit, secret scan. *Verification: R (CI logs).*
- **REQ-802** — The Rust toolchain is pinned. Production code contains no `unwrap`, `expect`, `panic!`, `todo!`, or `unimplemented!`, except an `unwrap` on an invariant that cannot fail, justified in a comment. No `unsafe` without an ADR, a SAFETY comment, and tests. *Verification: R (lint configuration in CI).*
- **REQ-803** — Before any public announcement: README (stating unofficial status and risks), CONTRIBUTING, CODE_OF_CONDUCT (recognised text with a real contact), SECURITY, LICENSE (chosen by ADR), CHANGELOG (Keep a Changelog) exist and are accurate. *Verification: R (checklist at end of M5).*
- **REQ-804** — Each requirement cites at least one automated test or a dated manual verification record in `docs/verification/`; each ADR is cited by the commits or files that apply it. *Verification: R (traceability table at each milestone end).*

## 6. Provider capability matrix (single source of truth)

Status as of 2026-12-26 (revision 0.1.1). Legend: **Supported** = planned and compliant; **Supported — accepted risk** = planned capability relying on Deezer's undocumented web-player interface, forbidden by Deezer's terms and accepted by dated maintainer decision D0 (2026-12-26) under AGENT.md R4 and REQ-206 to REQ-211; **Conditional** = only when stated prerequisites are met; **Unsupported** = not offered; **Forbidden** = not permitted by provider or guardrail; **To verify** = not yet checked, verified in G1 and before the provider's milestone; **n/a** = not applicable.

| Capability | Local library (secondary provider) | OpenSubsonic / Subsonic (candidate secondary) | Deezer unofficial web-player interface (primary provider) |
|---|---|---|---|
| Catalogue metadata (artist, album, track) | Supported (file tags) | To verify | Supported — accepted risk (public API where available; web gateway for account data) |
| Search | Supported (local index) | To verify | Supported — accepted risk (public API) |
| Full-track playback | Supported | Supported (user's own server) | Supported — accepted risk (own paid subscription; encrypted stream decrypted in memory) |
| Preview (30 s) | n/a | n/a | n/a (full playback under subscription; official previews not used) |
| Playlists | Supported (local) | To verify | Supported — accepted risk (own account; subscription scope) |
| Favourites | Supported (local) | To verify | Supported — accepted risk (own account) |
| Lyrics | Unsupported in v1 (scope) | To verify | To verify |
| Audio quality options | Supported (source format, no transcoding) | To verify | Conditional — accepted risk (up to subscription entitlement; exact options to verify at G1) |
| Radio / Mix / Flow | Unsupported in v1 (scope) | To verify | To verify (account Mix/Flow via web gateway if covered by the decision) |
| Pagination | Supported (local list) | To verify | To verify |
| Rate budget | n/a (local) | n/a (user's server) | To verify (Deezer publishes no number; conservative self-imposed limit fixed at G1) |
| Authentication | None | To verify | Supported — accepted risk (listener's own ARL session cookie or web sign-in; Keychain only) |
| Offline audio cache on disk | n/a (files are local) | n/a (server-side) | Forbidden (product guardrail: never on disk) |
| Listen reporting | n/a | n/a | Supported — required (report each played track to Deezer) |
| Use constraints | None | None | Personal, non-commercial use; unofficial client; paid accounts only; no download or export; no ad skipping; no quality above entitlement |
| Other constraints | DRM files out of scope | Spec licence and server terms to verify | Outside Deezer developer terms (and consumer terms in Deezer's reading); account suspension, legal and takedown risk accepted by decision D0; endpoint breakage possible; neutral name and unofficial notice required |

Sources for this matrix: `docs/compliance/deezer.md` (including §3.1 and §6), `docs/research/2026-12-26-deezer-api-status.md`, `docs/research/2026-12-26-native-clients-prior-art.md`, `docs/research/2026-12-26-legal-playback-sources.md`. Provider selection is recorded in `docs/g0/decision.md` §8 (trajectory E). Audius and Jamendo are not part of this revision; they stay documented in the research notes as optional legal providers.

## 7. Initial non-functional constraints

Numbers are deliberately absent at v0.1.1. Quantified budgets and their measurement protocol are produced at G1 and archived in `docs/verification/` (AGENT.md §7.B).

- **NFR-001 Toolchain** — Rust stable, version pinned in project configuration. MSRV policy written in a G1 ADR.
- **NFR-002 Platform** — macOS; Apple Silicon first. Minimum macOS version and any Intel support decided by a G1 ADR.
- **NFR-003 Performances and energy** — G1 defines budgets and protocol for: cold and warm start time; resident memory at rest and during playback; CPU and energy impact during playback on Apple Silicon; interface smoothness at 60 Hz and 120 Hz; time before first sound; package size. Each budget is justified by a reference, not invented.
- **NFR-004 Privacy** — Local-first. No telemetry, analytics, or third-party tracking. Any future diagnostic feature is explicit, opt-in, and documented.
- **NFR-005 Security** — Secrets in Keychain; guardrails of REQ-206 to REQ-211; least privilege; minimal entitlements; dependency vulnerability and license audits in CI; threat model at G1 in `docs/security/threat-model.md`.
- **NFR-006 Accessibility** — VoiceOver, full keyboard navigation, logical focus order, contrast, Reduce Motion, no colour-only information.
- **NFR-007 Localization** — French and English minimum; user-visible strings outside code.
- **NFR-008 Resilience** — Explicit timeouts, bounded retries with backoff, cancellation support, event-driven updates without busy polling.
- **NFR-009 Maintainability** — Small documented APIs, formatting and lint checks, minimal dependencies with written justification, no dead or commented-out code; repository content in English.
- **NFR-010 Licensing** — Project license chosen by a Phase 1 ADR; dependency license allowlist enforced in CI; third-party notices as required.
- **NFR-011 Logging** — Structured, level-appropriate, secrets redacted, no verbose logs in release.
- **NFR-012 Distribution** — Packaging, signing, notarization, and update policy decided in a G1 ADR; no administrator privilege required at runtime.

## 8. Compliance constraints

- `docs/compliance/deezer.md` is the reference for any Deezer capability. Official API capabilities stay classified per the terms; the undocumented web-player capabilities are classified Forbidden by Deezer terms and enabled only under the dated maintainer decision D0, AGENT.md R4, and REQ-206 to REQ-211.
- Any new provider requires a dated compliance note in `docs/compliance/` before its first capability is enabled.
- Any conflict between this SPEC and `AGENT.md` is resolved by asking the maintainer (AGENT.md R12).

## 9. Traceability and change control

- Requirements use stable identifiers `REQ-xxx`; non-functional constraints use `NFR-xxx`. Removed requirements are never renumbered.
- Revision 0.1.1 (2026-12-26): REQ-203, REQ-205, REQ-206 revised; REQ-207, REQ-208, REQ-209, REQ-210, REQ-211 added; REQ-502 revised; objectives, non-objectives, glossary, capability matrix, and compliance section updated after decision D0. No requirement removed or renumbered.
- The test and verification mapping (AGENT.md §10.1) is completed from M1 in the milestone plan and checked at each milestone end.
- Changes to requirements follow a gate or an ADR; the change history is kept in git.
