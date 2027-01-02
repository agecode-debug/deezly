# Threat Model — Deezly

- Version: 1.0 (gate G1)
- Date: 2026-12-27
- Status: Validated at G1 (2026-12-27); TM-03 and the Deezer residual risk updated by ADR 0016 (repository public without prior legal advice).
- Scope: Deezly v1 on macOS 15+ arm64: the app bundle, its local data, its credentials, its network exchanges with providers (Deezer unofficial provider, local library; later providers follow this model review).
- Review triggers: new provider, new credential kind, new entitlement, new network destination, new dependency class, signing/update change, telemetry proposal, each milestone gate, and a yearly review.

## 1. Method

Assets are listed first, then adversaries and trust boundaries, then threats with mitigations mapped to requirements, ADRs and tests or checklists. "Residual" marks what remains after mitigations. Nothing here replaces the Deezer terms analysis (`docs/compliance/deezer.md`) or legal advice.

## 2. Assets

| ID | Asset | Sensitivity |
|---|---|---|
| A1 | Deezer session cookie (ARL) | Secret: grants full access to the listener's Deezer account |
| A2 | Deezer stream decryption key material | Secret: unlocks audio streams; never persisted |
| A3 | Account data (profile, e-mail, playlists, favourites) | Personal data |
| A4 | Listening data (queue, history in queue snapshot, metadata cache) | Personal data (habits, tastes) |
| A5 | Local library files and folder bookmarks | Personal files; the app has read-only access |
| A6 | Local store and log files (`deezly.db`, `logs/deezly.log`) | Personal data; no secrets by design |
| A7 | App binary and bundle | Integrity: what the user runs |
| A8 | Dependency tree and build pipeline | Supply-chain integrity |
| A9 | Network traffic (requests, cookies, signed media URLs) | Secrets and personal data in transit |
| A10 | User's system and other data | Integrity and confidentiality of the Mac |

## 3. Adversaries

| ID | Adversary | Capability |
|---|---|---|
| T1 | Another local process or user on the same Mac | Reads files the user can read; may inspect process memory with same-user debug rights; cannot read the login Keychain without the user's authorisation (per-item prompts/ACLs) |
| T2 | Network attacker or malicious Wi-Fi / captive portal | Intercept, modify or redirect cleartext traffic; present invalid certificates |
| T3 | Attacker with access to the repository, CI logs or artifacts | Reads committed files, logs, test fixtures, crash output |
| T4 | Malicious or compromised dependency or crate maintainer | Runs code inside the app or build |
| T5 | Attacker controlling a download or update channel | Distributes a modified app |
| T6 | Malicious or compromised remote response (protocol endpoint, CDN, web-player bundle) | Sends crafted JSON, audio bytes, URLs or JavaScript |
| T7 | Shoulder-surfer or recipient of a shared log file | Reads what is on screen or in a log the user shares |
| T8 | Casual attacker of the Deezer account (credential stuffing, phishing) | Outside app control; the app must not make it easier |

## 4. Trust boundaries and surfaces

| Surface | Boundary | Notes |
|---|---|---|
| Keychain item | App ↔ macOS Keychain | Generic password, service `app.deezly.music.credentials`, account `deezer.session_cookie` (ADR 0007) |
| SQLite store | App ↔ local filesystem | No secrets stored; cache and external input treated as untrusted (ADR 0008, 0009) |
| Log files | App ↔ local filesystem / user sharing | Redaction by construction; local only (ADR 0010) |
| HTTPS to Deezer endpoints | App ↔ network | Gateway, media resolution, public API; ARL sent only to Deezer hosts (ADR 0015) |
| Resolved media URL and CDN bytes | App ↔ network | Signed/expiring URL; in memory only |
| Web-player client bundle | Network → key matcher | Treated as data, never executed; fingerprint check |
| Local media files | Filesystem → decoders and tag reader | Read-only, user-selected folders only (ADR 0009, 0013) |
| App bundle | Developer ↔ user | Ad-hoc signed today; not notarized; Developer ID later (ADR 0013) |
| Dependency tree | crates.io → build | Cargo.lock, `--locked`, licence and advisory gates (ADR 0011, 0012) |

## 5. Threats and mitigations

| ID | Threat | Mitigation | Where | Verification |
|---|---|---|---|---|
| TM-01 | ARL stolen from disk by another process or backup | Keychain only; never in preferences, SQLite, logs or files; requirement of this-device-only, non-synced accessibility class; sign-out deletes the item | ADR 0007, REQ-601 | Fake-store unit tests; dated Keychain manual checklist (M3, M5); search of store/log files for synthetic token in tests |
| TM-02 | Secret leaks into logs or error text | `SecretBytes` and key material render as `[REDACTED]`; no `Display`; HTTP logs contain method, host, path template, status, duration only; third-party log targets off even in debug; URLs stripped from errors | ADR 0010, ADR 0015, REQ-602 | Redaction unit tests with synthetic secrets at debug level; log-capture test on failed auth and stream resolution |
| TM-03 | Secret committed or embedded | No key constant, no key URL, no real fixture; synthetic keys generated in tests; gitleaks history scan in CI and before public opening; public repository (ADR 0016) with no secret in history | ADR 0012, ADR 0015, ADR 0016, R5, REQ-208 | CI `gitleaks git`; review |
| TM-04 | ARL intercepted or sent to the wrong host | HTTPS only with system TLS (`native-tls`); ARL attached explicitly as a header to Deezer gateway/media hosts only, not via a cookie jar; public API and CDN calls carry no ARL unless M3 verifies CDN needs it; redirects limited and sensitive headers not forwarded across hosts | ADR 0015 | httpmock tests asserting headers per endpoint; redirect test; manual network capture (M5) |
| TM-05 | Signed media URL leaks (logs, cache, disk, error) | URL held in memory only; never logged or persisted; stripped from errors; no HTTP disk cache; cover art memory-only | ADR 0008, 0010, 0015 | Unit tests on error formatting and logging; storage-layer test (REQ-209) |
| TM-06 | Decrypted audio written to disk | No audio write path exists; streaming decrypt in memory → decoder → ring buffer → output; storage layer has no audio API; local files opened read-only | ADR 0005, 0008, 0015, REQ-209, REQ-502 | Storage-layer tests; code review of write calls; manual check of no download/export action |
| TM-07 | Key material read from process memory by a same-user attacker or debugger | Key fetched per session, kept in memory only, zeroized on drop; not persisted; no core-dump opt-in | ADR 0007, 0015 | Unit test on zeroize wrapper; **residual accepted**: same-user debugger or memory dump can read live process memory |
| TM-08 | Local store tampered with or corrupted to influence behaviour | Schema validation, parameterised SQL only, cache payloads parsed as untrusted data and dropped on error, corrupted database quarantined and recreated, no secrets in the database | ADR 0008, 0009, REQ-501 | Fault injection: truncated/corrupt store, invalid JSON snapshot, invalid cache row (`deezly-store tests::{cache_payload_validation_rejects_invalid_payloads_and_keys, cache_corrupt_entry_deletion_and_entity_kind_constraint, corrupt_sqlite_file_fails_quick_check_and_is_quarantined}`) |
| TM-09 | Access to local files outside user-selected folders | App Sandbox, `files.user-selected.read-only`, app-scoped bookmarks; the local provider opens only bookmarked roots; resolved paths must stay inside their root (no `..` escape, no symlink escape outside the bookmarked root) | ADR 0009, 0013, REQ-605 | Unit tests on path containment; entitlements inspection |
| TM-10 | Crafted media file exploits decoders | Memory-safe Rust decoders (Symphonia, lofty); bounded buffers; size and duration sanity limits; decode errors become `InvalidContent`, never panics | ADR 0005, REQ-104 | Fuzz-style malformed fixture tests, error-mapping tests, advisory gate in CI |
| TM-11 | Crafted network response exploits parsers or exhausts resources | Strict schema validation with serde; response size limits; bounded pagination loops; timeouts (connect 5 s, total 20 s); bounded retries; ring and channel bounds | ADR 0003, 0006, 0015 | httpmock fault injection (invalid JSON, huge page, loop cursor, timeout, 429) |
| TM-12 | Malicious web-player bundle or key matcher abuse | Bundle fetched over HTTPS as data, never executed; matcher accepts only expected shape and length; SHA-256 fingerprint check; mismatch refuses playback; key entered manually stays in memory | ADR 0015 | Matcher unit tests with synthetic bundles; fingerprint-mismatch test |
| TM-13 | Compromised or typosquatted dependency | Cargo.lock committed, `--locked` builds, crates.io only, cargo-deny advisories/bans/sources, licence allowlist, minimal dependency set, new dependency justified in its PR | ADR 0011, 0012, AGENT.md §8.1 | CI `cargo deny check`; review |
| TM-14 | Modified app distributed as Deezly | No updater in v1; ad-hoc build limits stated; official releases only through the documented signed release procedure when Developer ID exists (notarized, stapled, EdDSA-signed updates in a later ADR) | ADR 0013 | Release checklist (M5) |
| TM-15 | Sandbox escape or privilege abuse through the app | Minimal entitlements (four, ADR 0013); no shell scripts at runtime, no admin prompt, no system protection disabled; Hardened Runtime; no JIT or dynamic code loading; `unsafe` limited to the narrow `deezly-ui/src/macos/` module | ADR 0004, 0013, REQ-605 | Entitlements and signature inspection; code review; CI lint `unsafe_code = "deny"` with documented exception |
| TM-16 | Use of someone else's session or account | The app states that only the listener's own paid account may be used; free accounts refused for playback; no credential import/export or sharing feature; sign-out leaves no session | ADR 0007, 0015, REQ-210 | Sign-in tests (free-plan refusal); manual check |
| TM-17 | Log sharing reveals listening habits | Logs stay local; no upload, export or e-mail feature in v1; About screen shows the log folder; user shares manually | ADR 0010 | Review; network capture checklist |
| TM-18 | Clipboard manager captures the pasted ARL | The app reads the clipboard only on explicit paste into the masked field, never automatically, and never writes the ARL back; **residual accepted**: OS or third-party clipboard managers may keep copies; the sign-in screen notes it | ADR 0007 | UI review; manual check |
| TM-19 | Telemetry or tracking | None by design; no analytics, crash reporter, update check or ads; traffic only to user-enabled providers | ADR 0010, REQ-603 | Network capture checklist (M5); dependency review |
| TM-20 | Account-scoped data left after sign-out | Sign-out deletes Keychain item, provider cache rows, provider queue entries and in-memory account state | ADR 0007, 0008, 0009, REQ-601 | Integration test with fake store; dated manual checklist |
| TM-21 | Unauthorised outbound destination | The provider only calls the endpoints of ADR 0015; local provider makes no network call; redirects restricted; no dynamic endpoint from server data except the CDN URL returned by the media call (host allowlist checked before request) | ADR 0015 | httpmock request-set assertion; host allowlist unit test |
| TM-22 | Sensitive data in crash output | Panic hook logs message and location only; no environment dump; no remote reporting | ADR 0010 | Unit test on hook output format |

## 6. Residual risks

- **Swap and compressed memory**: macOS may page process memory to disk; the app cannot control this. Audio and key material are never written to files by the app, but the OS swap is outside its control (accepted; disclosed).
- **Same-user memory inspection**: a process running as the same user with debugging rights can read the ARL and key from live memory (TM-07). Accepted for a desktop app; mitigations reduce lifetime and persistence.
- **Clipboard managers** (TM-18) and input-method or accessibility tools that read focused fields.
- **Undocumented Deezer interface**: account suspension, endpoint changes and legal risk are accepted by dated maintainer decisions D0 and ADR 0016 (`docs/compliance/deezer.md` §3.1, §9); the repository is public without prior legal advice (accepted risk).
- **Ad-hoc distribution**: without Developer ID and notarization, users cannot cryptographically verify the origin of a build; stated in release notes; resolved by ADR 0013 when a membership exists.
- **Third-party decoders and crates**: memory-safe Rust reduces memory-corruption risk but does not remove parser bugs; mitigated by advisories in CI, bounded inputs and prompt updates.
- **Out of scope**: kernel or hypervisor compromise, physical access with an unlocked session, coercion of the user, Deezer server compromise, compromise of the compiler or Apple toolchain, and legal compliance of the interface itself (handled in `docs/compliance/`).

## 7. Verification map

| Check | Covers | When |
|---|---|---|
| Unit tests: redaction, error formatting, host allowlist, path containment, schema validation, zeroize wrapper | TM-02, TM-05, TM-09, TM-11, TM-22 | M1–M3, CI |
| Fault injection: timeout, 429, expired session, invalid JSON, corrupt store, disk full, malformed media | TM-08, TM-10, TM-11 | M2–M4, CI |
| Storage-layer test: no audio or image written to disk | TM-05, TM-06 | M3, CI |
| Entitlements and signature inspection (`codesign -d --entitlements :-`, `codesign --verify --strict`) | TM-15 | M1 script, M5 release |
| Dated manual checklist: Keychain (store, read, delete, absence after sign-out, no secret in logs with `DEEZLY_LOG=debug`, no secret in store/log files) | TM-01, TM-02, TM-04, TM-20 | M3, M5 |
| Dated manual checklist: network capture during start, browse, playback, sign-out | TM-04, TM-19, TM-21 | M5 |
| Dated manual checklist: sign-in notice, no download/export action, sign-out cleanup | TM-06, TM-16, TM-20 | M3, M5 |
| CI: `cargo deny check`, gitleaks | TM-03, TM-13 | Every push/PR |

### 7.1 M3 verification notes (2027-01-01)

- **TM-02, TM-05, TM-06**: `deezly-app::storage playback_writes_no_audio_or_secret_to_disk_or_logs` runs the wired Deezer provider (httpmock, fake Keychain, manual session key, full decrypted read, one listen report) in a tempfile Application Support directory and scans every file and captured verbose log for synthetic ARL, license/track tokens, media signature, master/track keys, plaintext marker and encrypted-stream slice; it also asserts no audio or log file exists and that `deezly.db` exists. `deezly-app::logging::{default_filter_keeps_deezy_info_and_hides_debug_and_third_party, verbose_filter_captures_deezy_debug_and_never_third_party, directive_never_enables_third_party_targets}` show third-party targets stay off even in verbose mode; provider redaction tests already cover key, signed URL, ARL and tokens.
- **TM-01, TM-20**: dated Keychain manual checklist `docs/verification/m3-keychain-checklist.md` (2026-12-30) covers store/read/delete/delete_provider with synthetic secrets and no secret in logs or files; `deezly-app::session` expiry tests (fake Keychain credential deleted only when the in-memory session is gone, public 401 keeps it, prompt once per cycle, no retry) and sign-out integration test (clears in-memory session and credential, removes only provider queue entries, keeps local favourites/index) cover the M3 orchestration. M4 increment 2 adds schema version 3 `metadata_cache` restricted by table CHECK to public catalogue entity kinds only (`artist`, `album`, `track`, `public_playlist`; search pages and account-scoped rows are never written), with store-level provider purge (`deezly-store tests::cache_provider_purge_leaves_other_providers_and_user_data`, `purge_all_reports_reclaimed_bytes_and_keeps_user_data`); app sign-out wiring to purge provider cache rows and clear in-memory account state is delivered at M4 increment 3 (`deezly-app::app_core::sign_out_cancels_playback_purges_cache_and_removes_provider_queue_items`; §7.2).
- **TM-07, TM-12**: runtime key fetched lazily once per session, pinned SHA-256 fingerprint, mismatch/matcher-miss/download failure `Unavailable`, key held in `SecretBytes` and zeroized with the session (provider tests); paid-account read-only full-track live run with the runtime key passed on 2027-01-01 under M3-R6 (complete FLAC 25,275,843 bytes decrypted in memory and strictly decoded with the runtime key; Keychain item deleted and absent after exit; `docs/verification/m3-live-check.md` §7).
- **TM-04, TM-21**: live probe 2026-12-31 verified host allowlists, no cookie on CDN, HTTPS-only and bounded sequential CDN reads (`docs/verification/m3-live-check.md`, `docs/compliance/deezer.md` §11); the read-only `--full-track` live run passed 2027-01-01 under M3-R6 with the same hosts and 64 MiB bound (FLAC 25,275,843 bytes in 96 sequential 256 KiB ranges, decrypted in memory and strictly decoded, Keychain item deleted and absent after exit, no secret/token/signed URL/audio in the transcript; `docs/verification/m3-live-check.md` §7, `docs/verification/m3-report.md` §3.5).
- **M3-D7 gaps**: `playlist.update` `title` live-unverified, `listen.threshold` not observable from one report, HTTP 429/503 not provoked live.
- **Remaining manual checks**: visible onboarding/About notice, no download/export action in the interface, sign-out menu and network capture remain M4–M5; the 2026-12-31 paid-account probe recorded the provider-level checks under M3-R1.

### 7.2 M4 increment 3 verification notes (2027-01-02)

- **TM-02, TM-05, TM-06**: `deezly-app::full_pipeline full_deezer_playback_through_app_core_writes_no_audio_or_secret` plays a synthetic encrypted WAV stream through the application core with pause, seek, output stream invalidation and verbose file logging; it scans every file under the temp Application Support directory (`deezly.db`, `deezly.log`) and the captured logs for the synthetic ARL, license and track tokens, media signature, master and track keys, plaintext marker, ciphertext slice and loopback base URL, and asserts no audio file and no measurement file exist. `deezly-app::log_file` tests bound `deezly.log` and `deezly.log.1` to 2 MiB each (including oversized files capped at startup), keep the log directory at 0700 and verify the panic hook records only the panic message and source location.
- **TM-01, TM-20**: `deezly-app::app_core::{sign_out_cancels_playback_purges_cache_and_removes_provider_queue_items, sign_out_cancels_pending_sign_in_without_storing_credential}` verify that application sign-out cancels playback, deletes the Deezer credential through `CredentialStore`, purges only the Deezer cache rows, removes Deezer queue items while keeping local entries, clears the in-memory account and emits `SignedOut`; a sign-in that completes after sign-out stores no credential and emits no `SignedIn`. Sign-in stores the ARL only through `CredentialStore`. Startup corrupt-store handling is covered by `deezly-app::app_core::corrupt_store_startup_is_quarantined_without_crash`.
- **TM-08**: `deezly-app::app_core::{search_and_account_data_are_never_cached_and_clear_cache_reclaims_rows, stale_cache_refresh_auth_expired_triggers_sign_in_prompt, startup_cache_cleanup_runs_at_most_once_per_day, queue_store_failure_emits_event_and_store_stays_usable}` verify the cache entity exclusion rules, daily cleanup and `StoreError` surfacing without auto-retry; search pages and account-scoped data remain never cached; a stale refresh failing with an expired session prompts sign-in once while serving stale public metadata.

## 8. Sources

- AGENT.md §9, §7.B, §7.C, R4, R5; SPEC REQ-206–REQ-211, REQ-501–REQ-504, REQ-601–REQ-605, NFR-004, NFR-005, NFR-011
- ADR 0004, 0005, 0007, 0008, 0009, 0010, 0011, 0012, 0013, 0015
- `docs/compliance/deezer.md` §3.1, §6; `docs/research/2026-12-27-deezer-unofficial-interface.md`
- `docs/research/2026-12-27-platform-distribution-ci.md` §4 (sandbox, entitlements, notarization)
