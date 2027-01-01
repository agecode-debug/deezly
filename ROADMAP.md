# ROADMAP.md — Deezly

- Version: 0.2.12 (M3 increment 6 delivered on 2027-01-01: app wiring, session/sign-out orchestration, unofficial notice, target-restricted logging, local favourites service, storage-layer no-audio-on-disk evidence, probe `--full-track` mode and M3 close-out report; M3 awaiting validation pending M3-R6 to M3-R8)
- Date: 2027-01-01
- Status: G0, G1, M1 and M2 are closed (G1-D1, G1-D2, M1-R1 on 2026-12-27; M2-R1 on 2026-12-30; ADRs 0001–0017 Accepted). Repository visibility: public without prior legal advice (ADR 0016), <https://github.com/agecode-debug/deezly>. Public product name: Deezly (ADR 0017, brand risk accepted). M1 was ratified and closed by the maintainer on 2026-12-27 (decision M1-R1); the outcomes of decisions M1-R1 to M1-R4 and the evidence are in `docs/verification/m1-report.md`. M2 was validated on 2026-12-27 (`Je valide`), executed in increments 1–6 (PRs #6–#13) and ratified and closed by the maintainer on 2026-12-30 (decision M2-R1, answer "M2R1 oui"); the outcomes of decisions M2-R1 and M2-R2, the evidence and deviations M2-D1 to M2-D5 are in `docs/verification/m2-report.md`. The M3 plan (file-backed local library provider, Keychain credential store, Deezer provider under the ADR 0015 guardrails) was validated by the maintainer on 2026-12-30 (answer "parfaiis": M3-R1 yes, M3-R2 yes, M3-R3 confirmed, M3-R4 yes); M3 is in progress with increments 1–3 delivered (file-backed local provider and store schema version 2; macOS Keychain credential store with dated manual checklist; decision M3-R5 resolved by maintainer answer « Je valide continue »: option 1 accepted, to re-examine at packaging; isolated live-verification probe `spikes/deezer-probe/`, hardened in PRs #22–#26, whose paid-account live gate passed on 2026-12-31 with read-only and `--allow-writes` runs both `RESULT | PASS` — records in `docs/verification/m3-live-check.md`, `docs/research/2026-12-30-deezer-live-verification.md`, `docs/compliance/deezer.md` §11) increment 4 delivered in PR #28 (`main` at `cba4e9c`; `STATE.md` session 17), increment 5 delivered in PR #29 (`main` at `6112c48`; `STATE.md` session 18: media resolution, pinned runtime key with per-session cache, striped Blowfish-CBC in-memory decryption reader with 2 KiB seek alignment, bounded CDN ranged reads with concurrency 2 and one re-resolution on 403/410, detached `log.listen` report after a provisional 64 KiB threshold, shared contract and fault contract passing against httpmock, redaction and guardrail tests; 203 tests, 2 skipped), and increment 6 delivered in PR #30 (`main` at `9f4bc38`; `STATE.md` session 19: app wiring, session and sign-out orchestration, unofficial notice text, target-restricted logging, local favourites service, storage-layer no-audio-on-disk evidence, read-only probe `--full-track` mode, M3 close-out report `docs/verification/m3-report.md`; 220 tests passed, 2 skipped; 39 offline probe tests; PR CI 53178602182 and `main` CI 53178942784 success). **M3 is awaiting validation** (not yet ready to close): decisions M3-R6 (dated read-only `--full-track` live run with the maintainer's paid account, which closes exit criterion 6 under M3-R1), M3-R7 (ratify and close M3 after a passing run, accepting deviations M3-D1 to M3-D8) and M3-R8 (write the M4 plan) are pending. Open points: live verification of `playlist.update` `title`, provisional 64 KiB listen threshold and `listen.threshold`/`rate_limit.responses` live gaps, `metadata_cache` and account-scoped cache purge at M4 (REQ-503), and the pending complete-track live run. Version 0.1.1 was the G0 revision of 2026-12-26; 0.2 was the G1 dossier; 0.2.1 recorded G1 closure; 0.2.3 recorded M1 closure and the M2 plan; 0.2.4 recorded the M2 validation; 0.2.5 recorded M2 execution complete and ready to close; 0.2.6 records M2 closure and the M3 plan awaiting validation; 0.2.7 records M3 validation and increment 1 in progress; 0.2.8 records increment 2 delivered (PR #18) and M3-R5 resolved (option 1); 0.2.9 records the M3 increment 3 live verification gate passed on 2026-12-31 and probe hardening PRs #22–#26; 0.2.10 records increment 4 delivered and its follow-up review; 0.2.11 records increment 5 delivered (Deezer playback path, runtime key, in-memory decryption, listen reports, shared contract and fault contract; 203 tests, 2 skipped); 0.2.12 records increment 6 delivered, the M3 close-out report and M3 awaiting validation (decisions M3-R6 to M3-R8 pending).
- Rule: no milestone without verifiable exit criteria. Statuses: Not started / In progress / Awaiting validation / Ready to close — to ratify / Closed by maintainer. Only the maintainer declares a milestone closed (AGENT.md §10.2). Dates are not fixed; milestone plans are written and validated in `STATE.md` at each start (AGENT.md §3.2).

## Gates

| Gate | Status | Date | Reference |
|---|---|---|---|
| G0 — Scope and compliance | Closed by maintainer (decision D1) | 2026-12-27 | `docs/g0/report.md` §7 addendum |
| G1 — Architecture | Closed by maintainer (decisions G1-D1 and G1-D2) | 2026-12-27 | `docs/g1/report.md` §7–§8 addenda (ADRs 0001–0017 Accepted) |

## M0 — Framing (Phase 0, gate G0)

- **Objective**: fix scope, the dated governance decision (unofficial Deezer client under guardrails), compliance analysis, initial specification, trajectories, and roadmap.
- **Deliverables**: project letter; repository memory and structure; Deezer compliance analysis (including accepted-risk section); SPEC 0.1.1; G0 decision dossier (trajectory E adopted); ROADMAP; Phase 1 ADR list and maintainer questions; research notes; goal clarification addendum.
- **Requirements covered**: none implemented (no product code).
- **Exit criteria**:
  1. All Phase 0 deliverables exist, are dated, and record decision D0 and the AGENT.md amendment (`docs/g0/goal-clarification.md` §8).
  2. Every Deezer finding is backed by a primary source consulted on 2026-12-26; unverified items are marked.
  3. The maintainer validates revised G0 and answers the remaining decisions D1–D5 in `docs/g0/report.md`.
- **Status**: Closed by maintainer (decision D1, 2026-12-27).

## M1 — Skeleton, CI and tooling

- **Objective**: validated architecture and a buildable, checked, documented empty product skeleton.
- **Prerequisite**: G1 validated on 2026-12-27 (decisions G1-D1 and G1-D2; ADRs 0001–0017 Accepted); M1 plan written in `STATE.md` (session 8) and validated by the maintainer on 2026-12-27 (session 9).
- **Requirements covered**: REQ-101 (skeleton part), REQ-801, REQ-802; NFR-001, NFR-009, NFR-010.
- **Exit criteria**:
  1. All G1 ADRs are accepted by the maintainer; `SPEC.md` 0.2.3 (validated at G1; 0.2.2 adds the Deezly name under ADR 0017; 0.2.3 records M1 closure only), `docs/security/threat-model.md`, and the budgets protocol in `docs/verification/` are validated.
  2. The workspace builds on macOS arm64 with the pinned toolchain.
  3. CI runs on macOS arm64 and passes: format, Clippy with warnings denied, tests, documentation build, dependency license allowlist, vulnerability audit, secret scan.
  4. License decision (ADR 0011) is accepted; LICENSE-MIT, LICENSE-APACHE, README (public name Deezly per ADR 0017, unofficial status and risks stated), CONTRIBUTING, CODE_OF_CONDUCT (real contact channel), and SECURITY (real reporting channel) exist; `CHANGELOG.md` is updated.
  5. Branch and pull-request workflow is in use; main stays buildable; the public GitHub repository is opened once the criterion 4 files and the public name Deezly (ADR 0017) exist, after a full-history secret scan (ADR 0016).
- **Status**: Closed by maintainer (decision M1-R1, 2026-12-27). Plan validated 2026-12-27; all five exit criteria met (public repository, PRs #1–#4 merged, CI green, branch protection with required checks `ci`, `pr-title`, `dco`, private vulnerability reporting enabled; evidence and deviations in `docs/verification/m1-report.md`). Outcomes of decisions M1-R1 to M1-R4 and post-closure deviations: `docs/verification/m1-report.md` §2 and §4. M1 scope stays empty: no product code.

## M2 — Domain and fictitious provider

- **Objective**: provider-agnostic domain core and contract, proven with a fictitious provider and a second local/test provider.
- **Requirements covered**: REQ-102, REQ-103, REQ-104, REQ-105, REQ-106, REQ-201, REQ-202, REQ-301 (domain state machine), REQ-302, REQ-403, REQ-405.
- **Exit criteria**:
  1. Domain models and logic for catalogue, search, queue, playlists, favourites, and normalised errors are implemented with unit and property tests (queue invariants, pagination, persistence).
  2. The shared provider contract test suite exists and passes against the fictitious provider.
  3. A second local or test provider is added by touching only its module and its registration (proof of AGENT.md §7.A); core and interface unchanged.
  4. Capability model tests show that unsupported capabilities hide or disable actions with an explanation.
  5. CI passes with no real network access and no real credentials.
- **Status**: Closed by maintainer (decision M2-R1, 2026-12-30). Plan written in `STATE.md` (session 10) and validated on 2026-12-27 (session 11, "Je valide"); increments 1–6 executed on `feat/` branches with one pull request each (PRs #6–#11), plus the documentation-only close-out records PR #12 and PR #13; all five exit criteria demonstrated with evidence in `docs/verification/m2-report.md` §3 and concrete tests in `docs/verification/traceability.md`; outcomes of decisions M2-R1 and M2-R2 in `docs/verification/m2-report.md` §2. M2 scope unchanged: no Deezer code, no network access, no UI, audio or Keychain feature code.

## M3 — First real providers: Deezer (primary) and local library (secondary)

- **Objective**: implement the Deezer unofficial provider under the guardrails of `SPEC.md` REQ-206 to REQ-211, and the local library provider as secondary fallback.
- **Requirements covered**: REQ-203, REQ-204, REQ-205, REQ-206, REQ-207, REQ-208, REQ-209, REQ-210, REQ-211, REQ-401, REQ-402, REQ-404, REQ-601, REQ-604; NFR-005.
- **Exit criteria**:
  1. The Deezer provider passes the shared contract test suite against a local mock server or recorded fixtures: session sign-in (fake Keychain), catalogue, search, playlists, favourites, stream URL resolution, in-memory decryption hand-off. CI never contacts Deezer and holds no real credentials.
  2. The local library provider indexes and plays fixture files offline; supported formats match the G1 ADR.
  3. A dated compliance record exists: undocumented capabilities classified Forbidden by Deezer terms with the dated accepted-risk decision; private surface documented and minimal (REQ-207).
  4. Guardrail tests pass: CI secret scan; session cookie only through the Keychain abstraction; runtime key retrieval, never logged or persisted; storage-layer tests prove no audio written to disk; listen report sent on playback; rate limiter active; paid-account and entitlement checks.
  5. Fault-injection tests pass: timeout, HTTP 429, expired or invalid session (re-login prompt, no retry loop), invalid JSON or content, stream URL failure.
  6. A dated manual check with the maintainer's own paid Deezer account on macOS records: full track plays, unofficial notice visible on onboarding and about screen, no download or export action in the interface.
- **Status**: Awaiting validation — plan validated by the maintainer on 2026-12-30 (answer "parfaiis": M3-R1 yes, M3-R2 yes, M3-R3 confirmed, M3-R4 yes; `STATE.md` session 13). Increment 1 delivered (PR #16, `main` at `fa17898`): file-backed local provider (`LocalProvider`, folder scan with `lofty` 0.26.0 tags, read-only file streams, six format fixtures, shared contract suite) and store schema version 2 (`library_folders`, `library_tracks`, `local_favourites`, `LibraryIndex` and `LocalFavouritesStore` ports); 112 tests. Increment 2 delivered (PR #18, `main` at `c779887`): macOS Keychain credential store (`KeychainCredentialStore` with `security-framework` 3.7.0 generic-password calls in service `app.deezly.music.credentials`, non-synchronised local items, error mapping with platform causes, `MemoryCredentialStore` behind feature `testing`, dated manual checklist `docs/verification/m3-keychain-checklist.md`); decision M3-R5 resolved by maintainer answer « Je valide continue »: option 1 accepted (local non-synchronised login-keychain item with crate default protection for M3; re-examine at packaging, ADR 0013; `docs/research/2026-12-30-keychain-accessibility.md`); 119 tests (2 skipped). Increment 3 delivered in PR #20 and live-verified on 2026-12-31: isolated `spikes/deezer-probe/`, hardened in PRs #22–#26; maintainer paid-account runs under M3-R2: read-only (`RESULT | PASS | failures=0 findings=0 gaps=4`) and `--allow-writes` (`RESULT | PASS | failures=0 findings=0 gaps=2`), no secret, Keychain item absent at exit; records `docs/verification/m3-live-check.md`, `docs/research/2026-12-30-deezer-live-verification.md`, `docs/compliance/deezer.md` §11; probe suite then 36 tests. Increment 4 delivered in PR #28 (`main` at `cba4e9c`): Deezer provider session, catalogue, search, account library and rate limiter; 162 tests (2 skipped). Increment 5 delivered in PR #29 (`main` at `6112c48`): Deezer playback path, runtime key, in-memory decryption, listen reports, shared contract and fault contract; 203 tests (2 skipped). Increment 6 delivered in PR #30 (`main` at `9f4bc38`; PR CI 53178602182 and `main` CI 53178942784 success): app wiring (fake, local, Deezer; `default_registry`), session and sign-out orchestration, unofficial notice text, target-restricted logging, `LocalFavouritesService`, storage-layer no-audio-on-disk evidence, read-only probe `--full-track` mode and `docs/verification/m3-report.md`; 220 tests passed (2 skipped) and 39 offline probe tests. The 2026-12-31 live probe decoded a 128 KiB FLAC prefix only; the complete-track paid-account live run (`--full-track`, M3-R6) is pending, so M3 is awaiting validation. Decisions M3-R6 (run `--full-track`), M3-R7 (ratify and close M3 with deviations M3-D1 to M3-D8) and M3-R8 (write the M4 plan) are requested in the M3 report. Open points: `playlist.update` `title` live-unverified, provisional 64 KiB listen threshold and M4 lookahead re-verification, `listen.threshold`/`rate_limit.responses` live gaps, and `metadata_cache`/account-scoped cache purge at M4 (REQ-503).

## M4 — Audio playback and system integration

- **Objective**: complete listening experience and native macOS integration.
- **Requirements covered**: REQ-301, REQ-303, REQ-304, REQ-305, REQ-306, REQ-307, REQ-501, REQ-502, REQ-503, REQ-504, REQ-701, REQ-702, REQ-703 (baseline), REQ-704, REQ-706; NFR-003 (first measurement), NFR-008.
- **Exit criteria**:
  1. Audio pipeline plays, pauses, seeks, skips, and cancels without blocking the interface; no active polling (design review and tests).
  2. Playback state, queue, and persistence tests pass, including corrupt-store and disk-full fault injection; no streamed audio is written to disk.
  3. Now Playing, media keys, menus, shortcuts, and Preferences window work.
  4. Dated manual checklists (machine, macOS version, hardware, result) pass for: cold and warm start, play, pause, seek, next track, output change, sleep/wake, network loss and recovery, Bluetooth, AirPlay, dark and light mode, keyboard shortcuts.
  5. First measurement of each NFR-003 budget is archived in `docs/verification/` with protocol and machine; gaps to budget are listed.
- **Status**: Not started.

## M5 — Finish, accessibility, performance, release

- **Objective**: meet the Definition of Done (AGENT.md §10.2) and prepare a release package.
- **Requirements covered**: REQ-211, REQ-303 (final), REQ-602, REQ-603, REQ-605, REQ-702, REQ-703, REQ-704, REQ-705, REQ-801, REQ-802, REQ-803, REQ-804; NFR-002, NFR-003, NFR-004, NFR-006, NFR-007, NFR-011, NFR-012.
- **Exit criteria**:
  1. All CI checks pass: format, Clippy, tests, documentation, license allowlist, vulnerability audit, secret scan.
  2. Full manual checklist in `docs/verification/` is executed and dated: start, play, pause, seek, next track, output change, sleep/wake, network loss and recovery, Bluetooth, AirPlay, dark and light mode, keyboard shortcuts, VoiceOver, 120 Hz where hardware allows.
  3. Accessibility verified on every delivered screen: full keyboard, focus order, VoiceOver, contrast, Reduce Motion.
  4. Every NFR-003 budget measured per protocol and within its envelope; results archived.
  5. No open severity 1 or 2 anomaly; other anomalies are tracked in issues.
  6. `SPEC.md`, `ROADMAP.md`, `STATE.md`, `CHANGELOG.md`, and ADRs are up to date; open-source files are complete; README states unofficial status, risks, and non-affiliation; public name Deezly used (ADR 0017); only real captures or recordings.
  7. Packaging, signing, notarization, and update policy follow ADR 0013; unsigned-build limits are stated; the repository is public under ADR 0016 and any binary release is decided under ADR 0013.
  8. End-of-milestone report exists; status is set to "Ready to close — to ratify", never "Closed".
- **Status**: Not started.
