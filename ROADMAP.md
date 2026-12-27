# ROADMAP.md — Deezly

- Version: 0.1.1 (G0, revised)
- Date: 2026-12-26
- Status: Draft revised after maintainer decision D0 (2026-12-26, Option 2: unofficial Deezer client), submitted for G0 validation. Version 0.1 was the first issue of the same day.
- Rule: no milestone without verifiable exit criteria. Statuses: Not started / In progress / Awaiting validation / Ready to close — to ratify / Closed by maintainer. Only the maintainer declares a milestone closed (AGENT.md §10.2). Dates are not fixed; milestone plans are written and validated in `STATE.md` at each start (AGENT.md §3.2).

## Gates

- **G0** — Scope and compliance (Phase 0). Exits when the maintainer validates the revised deliverables in `docs/g0/report.md`.
- **G1** — Architecture (Phase 1). Exits when the maintainer validates the G1 dossier (ADRs 0001–0015, budgets, SPEC 0.2, threat model, prototypes). No product code before G1 validation.

## M0 — Framing (Phase 0, gate G0)

- **Objective**: fix scope, the dated governance decision (unofficial Deezer client under guardrails), compliance analysis, initial specification, trajectories, and roadmap.
- **Deliverables**: project letter; repository memory and structure; Deezer compliance analysis (including accepted-risk section); SPEC 0.1.1; G0 decision dossier (trajectory E adopted); ROADMAP; Phase 1 ADR list and maintainer questions; research notes; goal clarification addendum.
- **Requirements covered**: none implemented (no product code).
- **Exit criteria**:
  1. All Phase 0 deliverables exist, are dated, and record decision D0 and the AGENT.md amendment (`docs/g0/goal-clarification.md` §8).
  2. Every Deezer finding is backed by a primary source consulted on 2026-12-26; unverified items are marked.
  3. The maintainer validates revised G0 and answers the remaining decisions D1–D5 in `docs/g0/report.md`.
- **Status**: In progress — D0 answered (Option 2, 2026-12-26); revised deliverables submitted for validation.

## M1 — Skeleton, CI and tooling

- **Objective**: validated architecture and a buildable, checked, documented empty product skeleton.
- **Prerequisite**: G1 validated (Phase 1 dossier: ADRs 0001–0015 proposed, budgets protocol, SPEC 0.2, threat model).
- **Requirements covered**: REQ-101 (skeleton part), REQ-801, REQ-802; NFR-001, NFR-009, NFR-010.
- **Exit criteria**:
  1. All G1 ADRs are accepted by the maintainer; `SPEC.md` 0.2, `docs/security/threat-model.md`, and budgets protocol in `docs/verification/` are validated.
  2. The workspace builds on macOS arm64 with the pinned toolchain.
  3. CI runs on macOS arm64 and passes: format, Clippy with warnings denied, tests, documentation build, dependency license allowlist, vulnerability audit, secret scan.
  4. License decision (ADR) is accepted; LICENSE, README (unofficial status and risks stated), CONTRIBUTING, CODE_OF_CONDUCT, and SECURITY drafts exist; `CHANGELOG.md` (created in M0) is updated.
  5. Branch and pull-request workflow is in use; main stays buildable; repository kept private until legal advice on public release.
- **Status**: Not started.

## M2 — Domain and fictitious provider

- **Objective**: provider-agnostic domain core and contract, proven with a fictitious provider and a second local/test provider.
- **Requirements covered**: REQ-102, REQ-103, REQ-104, REQ-105, REQ-106, REQ-201, REQ-202, REQ-301 (domain state machine), REQ-302, REQ-403, REQ-405.
- **Exit criteria**:
  1. Domain models and logic for catalogue, search, queue, playlists, favourites, and normalised errors are implemented with unit and property tests (queue invariants, pagination, persistence).
  2. The shared provider contract test suite exists and passes against the fictitious provider.
  3. A second local or test provider is added by touching only its module and its registration (proof of AGENT.md §7.A); core and interface unchanged.
  4. Capability model tests show that unsupported capabilities hide or disable actions with an explanation.
  5. CI passes with no real network access and no real credentials.
- **Status**: Not started.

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
- **Status**: Not started.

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

- **Objective**: meet the Definition of Done (AGENT.md §10.2) and prepare a release package and public repository.
- **Requirements covered**: REQ-211, REQ-303 (final), REQ-602, REQ-603, REQ-605, REQ-702, REQ-703, REQ-704, REQ-705, REQ-801, REQ-802, REQ-803, REQ-804; NFR-002, NFR-003, NFR-004, NFR-006, NFR-007, NFR-011, NFR-012.
- **Exit criteria**:
  1. All CI checks pass: format, Clippy, tests, documentation, license allowlist, vulnerability audit, secret scan.
  2. Full manual checklist in `docs/verification/` is executed and dated: start, play, pause, seek, next track, output change, sleep/wake, network loss and recovery, Bluetooth, AirPlay, dark and light mode, keyboard shortcuts, VoiceOver, 120 Hz where hardware allows.
  3. Accessibility verified on every delivered screen: full keyboard, focus order, VoiceOver, contrast, Reduce Motion.
  4. Every NFR-003 budget measured per protocol and within its envelope; results archived.
  5. No open severity 1 or 2 anomaly; other anomalies are tracked in issues.
  6. `SPEC.md`, `ROADMAP.md`, `STATE.md`, `CHANGELOG.md`, and ADRs are up to date; open-source files are complete; README states unofficial status, risks, and non-affiliation; neutral public name used; only real captures or recordings.
  7. Packaging, signing, notarization, and update policy follow the G1 ADR; unsigned-build limits are stated; legal advice obtained or public release deferred.
  8. End-of-milestone report exists; status is set to "Ready to close — to ratify", never "Closed".
- **Status**: Not started.
