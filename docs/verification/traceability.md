# Traceability Table

- Version: 1.1 (M1 baseline; closure record)
- Date: 2026-12-27
- Rule: AGENT.md §10.1, REQ-804. Every `REQ-xxx` and `NFR-xxx` maps to at least one automated test or a dated manual verification record in `docs/verification/`.
- Status values: **Planned** (evidence not written yet), **In progress** (partial evidence at M1), **Verified** (evidence archived).
- Sources: `SPEC.md` 0.2.3 (48 REQ, 12 NFR), ADRs 0001–0017, `docs/verification/nfr-budgets.md`.

## Functional requirements

| ID | Requirement (short) | SPEC verification | Planned test or dated record | Milestone | Status |
|---|---|---|---|---|---|
| REQ-101 | Native macOS app; core in Rust | R, bundle build | Workspace build with Rust 1.101.0; `scripts/bundle.sh` output recorded in `docs/verification/m1-bundle-check.md` | M1 | In progress |
| REQ-102 | Domain depends on no concrete provider; add/remove provider only its module + registration | R, I (test provider) | `cargo metadata` dependency-rule test; fake and local provider registration proof (ADR 0002) | M2, M3 | Planned |
| REQ-103 | UI references no concrete provider | R (static dependency check) | `cargo metadata` test: no provider crate reachable from `deezly-ui` | M2 | Planned |
| REQ-104 | Normalised closed error set, cause preserved | U (mapping, cause) | Domain error-mapping unit tests; contract error-mapping cases (ADR 0006) | M2 | Planned |
| REQ-105 | Fixed capability set declared by every provider | U (capability model) | Domain capability-model unit tests; contract capability-consistency case | M2 | Planned |
| REQ-106 | Missing capability hides/disables action with an explanation | U (presentation logic), M | Presentation-logic unit tests; manual checklist (M4) | M2, M4 | Planned |
| REQ-201 | Fictitious or local test provider passes contract suite; CI never contacts a real provider | I | Contract suite run against fake provider; httpmock-only provider tests | M2, M3 | Planned |
| REQ-202 | Every provider passes the shared contract suite | I (each provider in CI) | CI nextest run for fake, local, Deezer (httpmock) | M2, M3 | Planned |
| REQ-203 | Unsupported unless authorised in writing; no circumvention for other providers | R (compliance review) | Compliance review against `docs/compliance/`; code review at each provider | M3, M5 | Planned |
| REQ-204 | Local provider indexes user folders, reads tags, plays offline; formats fixed by ADR | I (fixtures), M (offline) | Fixture tests for FLAC/MP3/M4A/AAC/ALAC/Ogg/WAV; offline playback checklist | M3, M4 | Planned |
| REQ-205 | Deezer session (ARL) Keychain only; other providers documented flows; no embedded secret | R, M (sign-in checklist) | Fake-store tests; dated Keychain sign-in checklist | M3 | Planned |
| REQ-206 | Deezer primary provider: catalogue, search, playlists, favourites, full playback under R4 | R, I (mock), M | httpmock contract tests; dated paid-account checklist | M3 | Planned |
| REQ-207 | Minimal undocumented surface; rate limiting | I (request set, rate limiter), R | httpmock test asserts exact paths and methods; paused-time rate-limiter test | M3 | Planned |
| REQ-208 | No secret committed; runtime key; CI secret scan | R (CI scan), U (redaction, no persistence) | `gitleaks git` in CI (configured at M1); redaction tests; synthetic-only fixtures | M1, M3 | In progress |
| REQ-209 | Deezer audio in memory only; no download or export | U or I (storage), R, M | Storage-layer tests; code review; manual checklist | M3, M4 | Planned |
| REQ-210 | Listen reports sent; paid account; entitlement respected | I (mock report), U, M | httpmock listen-report test; entitlement unit tests; manual checklist | M3 | Planned |
| REQ-211 | Unofficial notice; public name Deezly (ADR 0017); no Deezer logo/trademark misuse | M, R | README notice (M1); onboarding and About checklist (M4–M5); review | M1, M4, M5 | In progress |
| REQ-301 | Play, pause, resume, seek, skip, stop | U (state machine), M | Domain playback state-machine tests; manual checklist | M2, M4 | Planned |
| REQ-302 | Queue operations and invariants | P (property tests) | Proptest queue invariants and round-trips | M2 | Planned |
| REQ-303 | Playback commands never block; cancellation; no polling | U or I (concurrency), M, R | Tokio paused-time cancellation tests; manual responsiveness check | M4 | Planned |
| REQ-304 | Output device changes never crash; defined state | M (dated) | Manual checklist: default change, headphones, Bluetooth, AirPlay | M4 | Planned |
| REQ-305 | Sleep/wake and network loss recover or show clear error; bounded retry | F, M | Fault-injection tests (timeout, reset); manual checklist | M4, M5 | Planned |
| REQ-306 | Now Playing and hardware media keys | M | Manual checklist (`souvlaki`) | M4 | Planned |
| REQ-307 | Quality selection; undeclared or unentitled options hidden | U (presentation logic) | Presentation-logic unit tests with capability/entitlement fixtures | M2, M4 | Planned |
| REQ-401 | Search active source; pagination, empty results, errors | I (fixture pages), U (state) | Fixture pagination tests; domain state tests | M2, M3 | Planned |
| REQ-402 | Browse catalogue entities through metadata capability | I, M | Fixture tests; manual browse checklist | M3, M4 | Planned |
| REQ-403 | Local playlists: create, rename, delete, add, remove, reorder; stored locally | U, I (persistence) | Store and domain tests with tempfile database | M2, M3 | Planned |
| REQ-404 | Favourites for supported entities; local favourites | U, I | Store and provider tests | M3 | Planned |
| REQ-405 | Queue and position restored or explicitly reset | U, M | Queue-snapshot round-trip tests; manual relaunch check | M2, M4 | Planned |
| REQ-501 | Application Support store, versioned schema, corrupt store quarantined | F (corrupt store) | Fault-injection tests: truncated/corrupt file, quarantine naming, fresh database | M2 | Planned |
| REQ-502 | Streaming audio never on disk; local files read-only | U or I (storage), R | Storage-layer tests; dependency/code review | M3, M4 | Planned |
| REQ-503 | Metadata cache per provider terms; purge from preferences | U, M | Cache TTL/size/eviction tests; purge checklist | M4 | Planned |
| REQ-504 | Full disk or write failure surfaces error without crash or corruption | F | Injected store error tests (disk full) | M2, M4 | Planned |
| REQ-601 | Credentials in Keychain only through testable abstraction; sign-out deletes all | U (fake), M (Keychain checklist) | Fake-store tests; dated Keychain checklist (M3, M5) | M3, M5 | Planned |
| REQ-602 | Logs redact secrets; verbose logging off by default | U (redaction), R | Log-capture redaction tests with synthetic secrets | M4 | Planned |
| REQ-603 | No telemetry or ads; traffic only to enabled providers | M (network capture), R | Dated network-capture checklist | M5 | Planned |
| REQ-604 | Expired or revoked credentials end operation; new sign-in; no retry loop | F (401/403) | Fault-injection tests: 401/403 clears fake store and asks sign-in once | M3 | Planned |
| REQ-605 | Minimal entitlements; no admin; no hidden scripts; no disabled protections | R (entitlements, signature) | `codesign -d --entitlements` check at M1; review at M5 | M1, M5 | In progress |
| REQ-701 | Complete menu bar, shortcuts visible, Preferences window | M, R | Manual checklist (M4) | M4 | Planned |
| REQ-702 | Light/dark follows system; contrast; no colour-only state | M (accessibility checklist), R | Manual accessibility checklist | M4, M5 | Planned |
| REQ-703 | Full keyboard navigation; focus order; VoiceOver labels | M (VoiceOver, keyboard) | Dated VoiceOver and keyboard checklist | M4, M5 | Planned |
| REQ-704 | Reduce Motion respected; 60/120 Hz within budget | X (protocol P6) | `DEEZLY_MEASURE=1` frame capture; NFB-08 and NFB-09 records | M4, M5 | Planned |
| REQ-705 | French and English UI; strings in localisation resources | R or static check | Static test: no hard-coded UI strings; en.ftl and fr.ftl key parity | M4, M5 | Planned |
| REQ-706 | Window restores size/position; full screen; minimum size; no clipped content | M | Manual checklist | M4 | Planned |
| REQ-801 | CI on macOS arm64 on push and PR: format, Clippy, tests, docs, licences, advisories, secret scan | R (CI logs) | `.github/workflows/ci.yml` (configured at M1); CI run archived in STATE | M1 | In progress |
| REQ-802 | Pinned toolchain; no unwrap/expect/panic/todo/unimplemented; no unsafe without ADR | R (lint configuration) | `rust-toolchain.toml`, workspace lints, Clippy `-D warnings` in CI (M1) | M1 | In progress |
| REQ-803 | Open-source files exist before public announcement | R (checklist) | README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, LICENSE-MIT, LICENSE-APACHE, CHANGELOG (M1) | M1 | In progress |
| REQ-804 | Each requirement cited; each ADR cited by its commits/files | R (traceability) | This table; Conventional Commit titles, bodies, REQ/ADR references and DCO sign-off on every commit (all 20 commits rewritten on 2026-12-27, decision M1-R2; required `dco` check); reviewed at each milestone end | M1+ | In progress |

## Non-functional requirements

| ID | Requirement (short) | Planned test or dated record | Milestone | Status |
|---|---|---|---|---|
| NFR-001 | Rust 1.101.0 pinned, edition 2024, target aarch64-apple-darwin | `rust-toolchain.toml`, build log (rustc 1.101.0) in `m1-bundle-check.md`; CI | M1 | In progress |
| NFR-002 | macOS 15.0 minimum, arm64 only | `.cargo/config.toml`, `Info.plist`, `otool -l` minos 15.0 (M1); `min-os` workflow on `macos-15` at tags/manual | M1, M5 | In progress |
| NFR-003 | Performance and energy budgets | Protocol P1–P8 in `docs/verification/nfr-budgets.md`; first records at M4, final at M5 | M4, M5 | Planned |
| NFR-004 | Privacy: local-first, no telemetry or remote error reporting | Code review; network-capture checklist at M5 | M5 | Planned |
| NFR-005 | Security: Keychain only, guardrails, least privilege, allowlist, threat model | Threat model; four-entitlement check (M1); Keychain checklist (M3); `cargo deny check` in CI | M1, M3, M5 | In progress |
| NFR-006 | Accessibility: VoiceOver, keyboard, focus, contrast, Reduce Motion | Dated accessibility checklists at M4 and M5 | M4, M5 | Planned |
| NFR-007 | Localisation: French and English in Fluent resources | Fluent key-parity test; manual language switch | M4, M5 | Planned |
| NFR-008 | Resilience: timeouts, bounded retries, cancellation, no polling | Paused-time unit tests; fault-injection suite; design review | M3, M4 | Planned |
| NFR-009 | Maintainability: ten crates, dependency rules, documented APIs, fmt/Clippy gates, English content | Workspace skeleton, lints, fmt/Clippy in CI (M1); dependency-rule test at M2 | M1, M2 | In progress |
| NFR-010 | Licensing: MIT OR Apache-2.0; allowlist via cargo-deny; notices at release | Licence files and `deny.toml` (M1); third-party notices at M5 | M1, M5 | In progress |
| NFR-011 | Logging: structured local logs, redaction, bounded files, `DEEZLY_LOG` | Redaction tests; rotation tests; release log review | M4, M5 | Planned |
| NFR-012 | Distribution: `.app` bundle by script, sandbox, minimal entitlements, ad-hoc; no admin rights | Bundle, codesign and entitlements output recorded in `m1-bundle-check.md`; release checklist at M5 | M1, M5 | In progress |

## M1 snapshot (2026-12-27)

- Skeleton: ten crates build with Rust 1.101.0; `cargo fmt --check`, Clippy (`-D warnings`), nextest (0 tests), doc tests, and `cargo doc` (`-D warnings`) pass locally (see `docs/verification/m1-bundle-check.md`).
- Gates: `deny.toml` and `.gitleaks.toml` in place; `cargo deny --locked check` and `gitleaks git` pass locally; CI workflow configured.
- Files: `LICENSE-MIT`, `LICENSE-APACHE`, `README.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md` present.
- Bundle: `scripts/bundle.sh` produces `dist/Deezly.app`, ad-hoc signed with Hardened Runtime and four entitlements; `otool -l` shows minos 15.0.
- Public repository: <https://github.com/agecode-debug/deezly>; M1 closed by maintainer decision M1-R1 on 2026-12-27; CI runs [52117571350](https://github.com/agecode-debug/deezly/actions/runs/52117571350) (PR #1), [52117679372](https://github.com/agecode-debug/deezly/actions/runs/52117679372) (`main`, pre-rewrite `d729671`, now `0c7c54d`), [52117863057](https://github.com/agecode-debug/deezly/actions/runs/52117863057) (PR #2) and [52118558790](https://github.com/agecode-debug/deezly/actions/runs/52118558790) (`main`, pre-rewrite `6067507`, now `b7da99b`) pass; branch protection requires `ci`, `pr-title` and `dco`; `min-os` run [52120444631](https://github.com/agecode-debug/deezly/actions/runs/52120444631) passes on `macos-15` (macOS 15.8.3, arm64).
- History rewrite (2026-12-27, decision M1-R2): all 20 commits on `main` rewritten without content changes (message and committer identity only) with bodies, REQ/ADR references and DCO sign-off (mapping in `STATE.md` session 10); CI run [52125687534](https://github.com/agecode-debug/deezly/actions/runs/52125687534) passes on the rewritten `main` (`a120980`).
- Test names listed as "planned" are indicative; concrete identifiers are added when each test is written.
