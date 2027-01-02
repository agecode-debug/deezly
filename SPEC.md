# SPEC.md — Deezly

- Version: 0.2.5 (G1 validated; M1, M2 and M3 closed)
- Date: 2027-01-02
- Status: Validated at G1 by maintainer decisions G1-D1 and G1-D2 on 2026-12-27 (SPEC 0.2; `docs/g1/report.md` §7); milestones M1, M2 and M3 closed by maintainer decisions M1-R1 on 2026-12-27, M2-R1 on 2026-12-30 and M3-R7 on 2027-01-02. Version 0.1.1 (G0, revised, 2026-12-26) was validated by maintainer decision D1 on 2026-12-27.
- Changes: any change to this document passes through a gate or an ADR (AGENT.md §4). Version 0.2 consolidated the capability matrix (§6), quantified the non-functional budgets (§7, protocol in `docs/verification/nfr-budgets.md`), and added the target architecture (§10). Version 0.2.1 recorded G1 validation and updated the repository-visibility constraint and the ADR statuses under ADR 0016. Version 0.2.2 updates REQ-211, O4, N5 and the §6 constraint for the public product name Deezly (ADR 0017); no requirement was added or removed (48 REQ, 12 NFR). Version 0.2.3 records the closure of M1 (decision M1-R1, 2026-12-27); no requirement was added or removed (48 REQ, 12 NFR). Version 0.2.4 records the closure of M2 (decision M2-R1, 2026-12-30); no requirement was added or removed (48 REQ, 12 NFR). Version 0.2.5 records the closure of M3 (decision M3-R7, 2027-01-02); no requirement was added or removed (48 REQ, 12 NFR).
- Provider capability matrix: §6 (single location). Target architecture: §10. Decisions: ADR 0001–0017 (`docs/adr/`), all Accepted; repository visibility: ADR 0016; public name: ADR 0017.

## 1. Purpose and scope

Deezly is a native remake of the Deezer desktop client for macOS, written in Rust. It is an **unofficial** client: the Deezer provider plays the listener's own catalogue with the listener's own paid subscription through Deezer's undocumented web-player interface, under the guardrails of AGENT.md R4 and REQ-206 to REQ-211. The core is provider-agnostic from the start; legal sources (local library, OpenSubsonic/Subsonic) are secondary providers and fallbacks. Version 1 targets macOS, with Apple Silicon first. The product is open source and has no revenue model.

## 2. Objectives and non-objectives

### Objectives

- O1 — Native macOS application with a Rust core; UI technology fixed by a G1 ADR.
- O2 — Provider-agnostic domain core and capability model; adding or removing a provider touches only its module and registration.
- O3 — Full Deezer playback (catalogue, search, playlists, favourites, queue, playback) for the signed-in listener's own paid subscription — the primary product goal.
- O4 — Guardrails by construction: session cookie only in the Keychain; no secret or key in the repository; decryption key obtained at runtime; audio only in memory; no download or export; listen reports; rate limiting; paid accounts only; unofficial notice; public name Deezly (ADR 0017, brand and trademark risk accepted) without implying affiliation (AGENT.md R4; REQ-206 to REQ-211).
- O5 — macOS quality: menus, shortcuts, Now Playing and media keys, dark/light mode, accessibility, French and English.
- O6 — Engineering showcase: traceable requirements, ADRs with sources, automated checks in CI, dated manual verification, measured budgets, explicit decision and risks.
- O7 — Legal secondary providers available through the same provider contract as fallback: local library in M3; OpenSubsonic/Subsonic optional later (G0 decision D4 pending, not scheduled in M3); Audius deferred (D4 default).

### Non-objectives

- N1 — No ad skipping, no quality above subscription entitlement, no free-account circumvention; Deezer playback requires a paid account.
- N2 — No audio written to disk, no download or export, no local copies of streamed content.
- N3 — No telemetry, advertising, remote error reporting by default, own accounts, or server component; no revenue model.
- N4 — No Windows, Linux, or mobile targets in v1; no cloud backend.
- N5 — No Deezer affiliation, Deezer logo, or brand misuse; public name Deezly (ADR 0017, brand risk accepted); prominent "unofficial, not affiliated with Deezer" notice.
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
- UC-04 — Play the local library as a secondary source, including offline for local files; an OpenSubsonic/Subsonic server is an optional later secondary source (G0 decision D4 pending).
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
- **REQ-211** — The application shows a prominent "unofficial, not affiliated with Deezer" notice (onboarding and about screen), uses the public product name "Deezly" (ADR 0017; brand and trademark risk accepted by dated maintainer decision) without implying affiliation, and uses no Deezer logo or trademark outside Deezer's guidelines. *Verification: M, R.*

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

Consolidated at G1, status as of 2026-12-27 (revision 0.2). Legend: **Supported** = planned and compliant, with the limits stated in the cell; **Supported — accepted risk** = planned capability relying on Deezer's undocumented web-player interface, forbidden by Deezer's terms and accepted by dated maintainer decision D0 (2026-12-26) under AGENT.md R4 and REQ-206 to REQ-211; **Unsupported** = not offered in v1 and declared unsupported by the provider; **Forbidden** = not permitted by provider or guardrail; **Deferred** = not scheduled in M3 or v1; for OpenSubsonic/Subsonic this follows the G0 decision D4 default (optional later, decision pending); **n/a** = not applicable. Detail of the contract, capabilities and error model: ADR 0006; Deezer provider: ADR 0015; cache: ADR 0008.

| Capability | Local library (secondary provider) | OpenSubsonic / Subsonic (candidate secondary) | Deezer unofficial web-player interface (primary provider) |
|---|---|---|---|
| Catalogue metadata (artist, album, track) | Supported (file tags) | Deferred | Supported — public API where available (availability Uncertain under Deezer terms; not covered by the D0 accepted risk; no cookie, no private catalogue endpoint; fresh metadata cache if unavailable) |
| Search | Supported (local index) | Deferred | Supported — public API where available (same Uncertain status; `Unavailable` otherwise, never a private search endpoint) |
| Full-track playback | Supported | Deferred | Supported — accepted risk (own paid subscription; encrypted stream decrypted in memory) |
| Preview (30 s) | n/a | Deferred | n/a (official previews are Uncertain under Deezer terms and are not implemented) |
| Playlists | Supported (local) | Deferred | Supported — accepted risk (own account; subscription scope) |
| Favourites | Supported (local) | Deferred | Supported — accepted risk (own account) |
| Lyrics | Unsupported in v1 (scope) | Deferred | Unsupported in v1 (declared Unsupported) |
| Audio quality options | Supported (source format, no transcoding) | Deferred | Supported — accepted risk: Standard (128 kb/s MP3), Better (320 kb/s MP3), High Fidelity (FLAC, up to 24-bit/192 kHz when entitled); limited to subscription entitlement, no silent downgrade (REQ-307) |
| Radio / Mix / Flow | Unsupported in v1 (scope) | Deferred | Unsupported in v1 (declared Unsupported) |
| Pagination | Supported (local list) | Deferred | Supported (cursor pages, opaque provider-scoped cursor; ADR 0006) |
| Rate budget | n/a (local) | Deferred | Supported — self-imposed policy: 1 request/s sustained, burst 5, `429`/`Retry-After` honoured; not a Deezer quota (ADR 0015) |
| Authentication | None | Deferred | Supported — accepted risk: listener's own ARL session cookie, entered by the user in a masked field, Keychain only; paid account required for playback (ADR 0007) |
| Offline audio cache on disk | n/a (files are local) | Deferred | Forbidden (product guardrail: never on disk; ADR 0008) |
| Listen reporting | n/a | Deferred | Supported — required: one report per played track that qualifies, sent through the gateway (ADR 0015) |
| Use constraints | None | Deferred | Personal, non-commercial use; unofficial client; paid accounts only; no download or export; no ad skipping; no quality above entitlement |
| Other constraints | DRM files out of scope | Deferred (compliance note required before any capability is enabled) | Outside Deezer developer terms (and consumer terms in Deezer's reading); account suspension, legal and takedown risk accepted by decision D0; endpoint breakage possible; public name Deezly (ADR 0017, brand risk accepted) and unofficial notice required; repository public without prior legal advice (ADR 0016, accepted risk); public binary release under ADR 0013 |

Sources for this matrix: `docs/compliance/deezer.md` (including §3.1, §6 and the G1 re-verification addendum §8), `docs/research/2026-12-26-deezer-api-status.md`, `docs/research/2026-12-26-native-clients-prior-art.md`, `docs/research/2026-12-26-legal-playback-sources.md`, `docs/research/2026-12-27-deezer-unofficial-interface.md`, `docs/research/2026-12-27-audio-stack.md` (§6 quality tiers), ADR 0006, ADR 0008, ADR 0015. Provider selection is recorded in `docs/g0/decision.md` §8 (trajectory E). OpenSubsonic/Subsonic is optional later per the G0 decision D4 default (decision pending; not scheduled in M3); Audius is deferred (D4 default); Jamendo is not part of this revision and stays documented in the research notes as an optional legal provider.

## 7. Non-functional constraints (quantified at G1)

Budgets are targets verified by dated measurement; the protocol, reference machine, tools and archive rules are in `docs/verification/nfr-budgets.md` (budget IDs NFB-01 to NFB-13). No product budget is measured at G1; the first measurement is taken at M4 and the final one at M5. A missed budget is fixed or changed through an ADR or this SPEC, never dropped silently.

| NFR-003 / REQ-704 budget | Value |
|---|---|
| Warm start | p50 ≤ 500 ms (p95 recorded) |
| Cold start | p50 ≤ 1.5 s (p95 recorded) |
| Memory at rest | ≤ 120 MB `phys_footprint` |
| Memory during playback | ≤ 250 MB `phys_footprint` |
| CPU during playback | ≤ 5 % of one core (mean) |
| CPU idle (paused) | ≤ 1 % of one core (mean) |
| Energy during playback | ≤ 4 percentage points per hour above the control run |
| Frame rate 60 Hz | frame interval p95 ≤ 16.7 ms; app work p95 ≤ 8 ms |
| Frame rate 120 Hz | frame interval p95 ≤ 8.3 ms; app work p95 ≤ 4 ms (not measurable at G1: no 120 Hz display) |
| First sound, local file | p95 ≤ 500 ms |
| First sound, Deezer | p95 ≤ 2 s |
| Package on disk | ≤ 60 MB (`.app` bundle) |
| Package compressed | ≤ 25 MB (ZIP or DMG) |

- **NFR-001 Toolchain** — Rust 1.101.0 pinned in `rust-toolchain.toml`, edition 2024, target `aarch64-apple-darwin`; the pinned toolchain is the only supported one (MSRV policy in ADR 0001).
- **NFR-002 Platform** — macOS 15.0 minimum, Apple Silicon (arm64) only; no Intel build in v1 (ADR 0014).
- **NFR-003 Performances and energy** — budgets in the table above; protocol, tools and reference machine in `docs/verification/nfr-budgets.md`.
- **NFR-004 Privacy** — Local-first. No telemetry, analytics, third-party tracking or remote error reporting; logs are local with secret redaction (ADR 0010). Any future diagnostic feature is explicit, opt-in, and documented.
- **NFR-005 Security** — Secrets in the macOS Keychain only (ADR 0007); guardrails of REQ-206 to REQ-211 (ADR 0015); least privilege and four sandbox entitlements (ADR 0013); dependency license allowlist and vulnerability audit in CI (ADR 0011, ADR 0012); threat model in `docs/security/threat-model.md`.
- **NFR-006 Accessibility** — VoiceOver, full keyboard navigation, logical focus order, contrast, Reduce Motion, no colour-only information; verified by dated manual checklists at M4 and M5 (ADR 0004).
- **NFR-007 Localization** — French and English minimum; all user-visible strings in Fluent resources outside code (ADR 0004, ADR 0006).
- **NFR-008 Resilience** — Explicit timeouts (connect 5 s, total 20 s), bounded retries with backoff (3 attempts for idempotent reads, jitter, `Retry-After` honoured up to 30 s), cancellation of in-flight work on track change, seek and sign-out, event-driven updates without busy polling (ADR 0003, ADR 0015).
- **NFR-009 Maintainability** — Ten-crate workspace with compile-time dependency rules (ADR 0002); small documented APIs (`missing_docs` denied), formatting and Clippy gates in CI, minimal dependencies with written justification, no dead or commented-out code; repository content in English (ADR 0001, ADR 0012).
- **NFR-010 Licensing** — Project license MIT OR Apache-2.0; dependency allowlist enforced by cargo-deny in CI; third-party notices at release (ADR 0011).
- **NFR-011 Logging** — Structured local logs (`tracing`), `info` for app crates by default in release, debug opt-in via `DEEZLY_LOG`, secrets redacted by construction, bounded files (2 × 2 MiB), no verbose logs in release (ADR 0010).
- **NFR-012 Distribution** — `.app` bundle built by script, sandboxed with minimal entitlements, ad-hoc signed locally; Developer ID signing and notarization when an Apple Developer Program membership exists; no auto-updater in v1; no administrator privilege required at runtime (ADR 0013).

## 8. Compliance constraints

- `docs/compliance/deezer.md` is the reference for any Deezer capability. Official API capabilities stay classified per the terms; the undocumented web-player capabilities are classified Forbidden by Deezer terms and enabled only under the dated maintainer decision D0, AGENT.md R4, and REQ-206 to REQ-211.
- Any new provider requires a dated compliance note in `docs/compliance/` before its first capability is enabled.
- Any conflict between this SPEC and `AGENT.md` is resolved by asking the maintainer (AGENT.md R12).

## 9. Traceability and change control

- Requirements use stable identifiers `REQ-xxx`; non-functional constraints use `NFR-xxx`. Removed requirements are never renumbered.
- Revision 0.2.5 (2027-01-02): records the closure of M3 by maintainer decision M3-R7; no requirement change. Requirements unchanged: 48 REQ, 12 NFR.
- Revision 0.2.4 (2026-12-30): records the closure of M2 by maintainer decision M2-R1; no requirement change. Requirements unchanged: 48 REQ, 12 NFR.
- Revision 0.2.3 (2026-12-27): records the closure of M1 by maintainer decision M1-R1; no requirement change. Requirements unchanged: 48 REQ, 12 NFR.
- Revision 0.2.2 (2026-12-27): REQ-211, O4, N5 and the §6 constraint updated for the public product name "Deezly" (ADR 0017, brand risk accepted). Requirements unchanged: 48 REQ, 12 NFR; no requirement removed or renumbered.
- Revision 0.2 (2026-12-27): G1 revision. Capability matrix consolidated with Deferred/Unsupported statuses and G1 decisions (§6); NFR-003 budgets quantified and other NFRs made concrete (§7); target architecture added (§10); header updated. Requirements unchanged: 48 REQ, 12 NFR; no requirement removed or renumbered.
- Revision 0.1.1 (2026-12-26): REQ-203, REQ-205, REQ-206 revised; REQ-207, REQ-208, REQ-209, REQ-210, REQ-211 added; REQ-502 revised; objectives, non-objectives, glossary, capability matrix, and compliance section updated after decision D0. No requirement removed or renumbered.
- The test and verification mapping (AGENT.md §10.1) is completed from M1 in the milestone plan and checked at each milestone end.
- Changes to requirements follow a gate or an ADR; the change history is kept in git.

## 10. Target architecture (G1)

**Crates and dependency rule** (ADR 0002; enforced by review and a `cargo metadata` test at M2):

| Crate | Role | Workspace dependencies |
|---|---|---|
| `deezly-domain` | Entities, queue and playlist rules, capability model, `ProviderError`, `MusicProvider` port, `CredentialStore` port, `Page`/cursor | none |
| `deezly-provider-contract` | Shared contract test suite (ADR 0006) | domain |
| `deezly-provider-fake` | Deterministic fictitious provider with fault injection | domain |
| `deezly-provider-local` | Local files: tags (lofty), index feed, read-only streams | domain |
| `deezly-provider-deezer` | Unofficial Deezer provider (ADR 0015): session, account library, stream resolution, in-memory decryption, listen report, rate limiter | domain |
| `deezly-audio` | Symphonia decode, rubato resample, cpal output, rtrb ring, pipeline controller (ADR 0005) | domain |
| `deezly-store` | SQLite: settings, library index, playlists, queue snapshot, metadata cache, migrations, quarantine (ADR 0008, 0009) | domain |
| `deezly-keychain` | Keychain `CredentialStore` and in-memory fake (ADR 0007) | domain |
| `deezly-app` | Composition root: provider registry, supervisor actor, playback orchestration, command/event API, logging | all non-UI crates |
| `deezly-ui` (bin `deezly`) | egui/eframe UI, macOS integration (muda, souvlaki, notify-rust, Reduce Motion), localisation | `deezly-app`, `deezly-domain` |

Rules: `deezly-domain` has no I/O, runtime, HTTP, database or UI; providers depend only on the domain; the UI references no provider crate; provider registration lives only in `deezly-app/src/providers.rs`; `deezly-app` is the only crate that wires ports to implementations (ADR 0002).

**Runtime and data flow** (ADR 0003): one Tokio multi-thread runtime owned by `deezly-app`; a single supervisor actor owns state, queue and playback; the UI sends `Command`s on a bounded channel (non-blocking) and reads `Event`s plus an immutable view-model each frame; the core signals repaint through an injected notifier. No polling loop; a 4 Hz display-only timer while playing.

**Authentication flow** (ADR 0007, ADR 0015): sign-in screen with the unofficial notice → listener pastes their own ARL into a masked field → `CredentialStore::store` (macOS Keychain, service `app.deezly.music.credentials`) → provider validates session and paid plan with one gateway call → profile shown on success; on 401/403 (`AuthExpired`) the stored item is deleted, no retry, sign-in is requested; sign-out deletes the Keychain item and account-scoped data.

**Playback flow** (ADR 0005, ADR 0015): play command → supervisor cancels any previous pipeline and calls `resolve_audio(track, quality)` on the active provider → provider resolves the stream (Deezer: gateway and media call, runtime key with SHA-256 fingerprint, ranged CDN reads decrypted in memory) and returns an `AudioSource` → bounded byte channel → decoder thread (Symphonia) → `rtrb` ring (≤ 2 s) → cpal output callback (gain, silence on underrun); position comes from the decoded sample counter; format conversion or rubato resampling only when the device rejects the source rate; device changes handled per cpal error kinds; end of stream drains the ring and emits `TrackEnded`. Plaintext audio exists only in memory.

**Data** (ADR 0008, ADR 0009, ADR 0010): SQLite database in Application Support (`app.deezly.music`): settings, library index, local playlists and favourites, queue snapshot, bounded metadata cache (24 h TTL, 16 MiB, purgeable); no audio or image files on disk; cover art in a 32 MiB in-memory LRU; local logs (2 × 2 MiB) with redaction by construction; no telemetry.

**Platform** (ADR 0004, ADR 0013, ADR 0014): macOS 15+, arm64; sandbox with four entitlements; ad-hoc signed bundle, no updater; egui/eframe 0.38.1 (wgpu, AccessKit) with muda menus, souvlaki Now Playing and media keys, notify-rust notifications, and a narrow `objc2` module for Reduce Motion.
