# STATE.md — Deezly

- Last updated: 2026-12-27 (session 11)
- Current phase: Phase 2 — **M1 closed** by maintainer decision M1-R1 on 2026-12-27; **M2 (domain and fictitious provider) ready to close — to ratify** (plan validated by the maintainer on 2026-12-27, "Je valide"; increments 1–6 executed in PRs #6–#11 plus the close-out record PR #12; end-of-milestone report in `docs/verification/m2-report.md`; only the maintainer closes a milestone). G0 and G1 are closed (2026-12-27); ADRs 0001–0017 are Accepted. Public product name: Deezly (ADR 0017, brand risk accepted); repository public without prior legal advice (ADR 0016): <https://github.com/agecode-debug/deezly>. Contact channel: GitHub account `agecode-debug` (private vulnerability reporting enabled), confirmed as the only channel by decision M1-R4. The public history was rewritten once on 2026-12-27 under decision M1-R2 so every commit carries a body, REQ/ADR references and DCO sign-off (mapping in session 10). M1 provides the empty workspace skeleton, open-source files, CI, branch protection and bundle script. M2 adds the provider-agnostic domain core and rules (48 tests), the SQLite local store (15 tests), the shared provider contract suite, the fictitious provider (15 tests) and the local fixture provider (8 tests), the provider registry, presentation logic and dependency-rule tests in `deezly-app` (13 tests), and pinned CI check tools; 99 tests in total. No Deezer code, no network access, no real credential, no UI, audio or Keychain feature code (AGENT.md §13).
- Session opening note (session 1): `STATE.md`, `SPEC.md`, and ADRs did not exist at session start; the folder contained only `AGENT.md`. The session opened Phase 0 (§12).

## Gate status

| Gate | Status | Date | Reference |
|---|---|---|---|
| G0 — Scope and compliance | Closed by maintainer (decision D1) | 2026-12-27 | `docs/g0/report.md` §7 addendum |
| G1 — Architecture | Closed by maintainer (decisions G1-D1 and G1-D2) | 2026-12-27 | `docs/g1/report.md` §7–§8 addenda (ADRs 0001–0017 Accepted) |

## M1 execution plan — validated by the maintainer on 2026-12-27 (written 2026-12-27, session 8)

- Status: **Closed by the maintainer on 2026-12-27** (decision M1-R1; `M1 validé` in session 9, ratified in session 10); increments 1–6 executed. Closing report with evidence, deviations and decisions M1-R1 to M1-R4 (the canonical record of the outcomes): `docs/verification/m1-report.md`.
- Objective: close the Phase 2 bootstrap — a buildable, checked, documented empty product skeleton that follows the accepted ADRs, with the open-source files in place and the repository opened publicly under ADR 0016.
- Inputs required from the maintainer before the public-opening increment: (1) public product name: answered — "Deezly" kept (ADR 0017); (2) contact/reporting channel: answered — GitHub account `agecode-debug` and GitHub private vulnerability reporting only (decision M1-R4); (3) validation: received.
- Scope: toolchain pin, workspace skeleton, lints, licence and secret gates, open-source files, CI workflows, traceability table, bundle script; no product feature code beyond empty crates and binary; no Deezer request; no binary release.

### Increments

1. **Toolchain and workspace skeleton**
   - Install Rust 1.101.0 with rustup on the reference machine; add `rust-toolchain.toml` (channel 1.101.0, profile minimal, components rustfmt + clippy, target aarch64-apple-darwin).
   - Workspace `Cargo.toml`: edition 2024, resolver 3, rust-version 1.101, `license = "MIT OR Apache-2.0"`, workspace lints of ADR 0012; 10 empty crates per ADR 0002 (`deezly-domain`, `-provider-contract`, `-provider-fake`, `-provider-local`, `-provider-deezer`, `-audio`, `-store`, `-keychain`, `-app`, `-ui` with binary `deezly`), each with a doc comment, minimal module layout and the dependency rules of ADR 0002.
   - `.cargo/config.toml` (`MACOSX_DEPLOYMENT_TARGET = "15.0"`), `rustfmt.toml`, `clippy.toml` (test allowances and documented allow list of ADR 0012).
   - Evidence: initial `Cargo.lock` generated and committed; `cargo build --workspace --locked`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` pass locally; `cargo metadata` shows the crate names.
2. **Dependency, licence and secret gates**
   - `deny.toml` (allowlist, advisories, bans, sources of ADR 0011), `.gitleaks.toml` (no allowlisted real-looking secret); `LICENSE-MIT`, `LICENSE-APACHE` (verbatim texts); `CHANGELOG.md` entry.
   - Evidence: `cargo deny check` and `gitleaks git --redact` pass locally; no secret in history.
3. **Open-source files**
   - `README.md` (public name Deezly per ADR 0017, three-sentence description, honest status, prerequisites, development start, short architecture, links to SPEC/ADR/ROADMAP, compliance and non-affiliation notice, license section "MIT OR Apache-2.0, at your option"); `CONTRIBUTING.md` (setup, verification commands, branch and commit conventions, ADR process, DCO sign-off, PR expectations); `CODE_OF_CONDUCT.md` (Contributor Covenant with the real contact channel); `SECURITY.md` (supported versions, real reporting channel, no invented response delays).
   - Evidence: files exist, internal links resolve, unofficial notice and risks stated (REQ-211).
4. **Public opening (ADR 0016)**
   - Preconditions: increments 1–3 done; public name Deezly (ADR 0017); contact channel GitHub account `agecode-debug` by default (session 9); full-history `gitleaks git` clean; plan validated.
   - Create the public GitHub repository `agecode-debug/deezly`, push `main` and the M1 branch for a pull request, record the URL and visibility change in `STATE.md` and `README.md`.
5. **CI and branch workflow**
   - `.github/workflows/ci.yml` (single job `ci` on `macos-26` arm64: checkout with full history, pinned toolchain, fmt, clippy, nextest, doctest, doc with `-D warnings`, cargo-deny, gitleaks; concurrency cancel-in-progress; `contents: read`); `.github/workflows/min-os.yml` (`workflow_dispatch` and tags `v*`, `macos-15` arm64); PR title check; action and cache versions verified at implementation time.
   - Open the first pull request on the public repository, enable branch protection on `main` (required check `ci`, linear history, pull request required), verify the public CI run, measure the real `ci` duration.
   - Evidence: CI green on the first PR; run duration and cost recorded (public repository: free standard runners).
6. **Traceability and bundle**
   - `docs/verification/traceability.md`: all 48 REQ and 12 NFR mapped to planned tests or manual checklists (AGENT.md §10.1), with current status "planned".
   - `scripts/bundle.sh`, `packaging/entitlements.plist` (four entitlements of ADR 0013), Info.plist fields from ADR 0013; build the release binary of the empty app, assemble `Deezly.app` with the working name, ad-hoc sign with `--options runtime` and entitlements, run `codesign --verify --strict` and `codesign -d --entitlements :-`, archive the output; check `otool -l` minimum OS = 15.0 (ADR 0014). If ad-hoc signing with Hardened Runtime or sandbox fails on the CommandLineTools-only machine, record the failure and resolve it before M5 (ADR 0013).
   - Evidence: script runs, verification outputs archived in `docs/verification/m1-bundle-check.md`.

### Expected evidence and checks

- All M1 exit criteria of `ROADMAP.md` demonstrated one by one; local build, fmt, clippy and doc clean; cargo-deny and gitleaks pass; public repository opened after the conditions of ADR 0016 (increment 4); CI green on the first pull request (increment 5); the traceability table covers 48 REQ and 12 NFR; codesign and otool outputs archived (increment 6).
- Tests: no product logic yet; tests are the dependency-boundary skeleton checks and CI gates; no network access, no real credentials.

### Risks and open points

- Toolchain download and clean build time on a 3-core runner: measure on the first PR; adjust caching (verified action) if needed.
- Ad-hoc signing with `--options runtime` and sandbox on a CommandLineTools-only machine: unverified until increment 6.
- Public name (D3): settled — Deezly (ADR 0017). Contact channel: GitHub account `agecode-debug` and GitHub private vulnerability reporting only (decision M1-R4).
- Public exposure starts with the push (ADR 0016): accepted maintainer risk; if a complaint arrives, follow the ADR 0016 re-examination conditions.
- Action and cache versions: verify at implementation time (ADR 0012).
- No product feature code in M1; no Deezer live request; no binary release.

## M2 execution plan — validated by the maintainer on 2026-12-27 (written 2026-12-27, session 10)

- Status: **Ready to close — to ratify** — validated by the maintainer on 2026-12-27 ("Je valide"); increments 1–6 executed on `feat/` branches with one pull request each (PRs #6–#11), plus the close-out record PR #12. Closing report with exit criteria, evidence, deviations and decisions M2-R1 to M2-R2: `docs/verification/m2-report.md`. Only the maintainer closes the milestone (AGENT.md §10.2).
- Objective: provider-agnostic domain core and provider contract, proven by a fictitious provider and a second local/test provider; first real test suites in CI; CI check tools pinned (decision M1-R3); `--no-tests=pass` removed.
- Inputs: `ROADMAP.md` M2 exit criteria; ADRs 0002, 0003, 0006, 0009, 0011, 0012; `SPEC.md` REQ-102 to REQ-106, REQ-201, REQ-202, REQ-301, REQ-302, REQ-403, REQ-405; decisions M1-R1 to M1-R4.
- Scope: domain models and rules, capability model, normalised errors, provider port and contract suite, fake provider, minimal fixture-backed local/test provider, minimal SQLite store for local playlists and queue snapshot, composition-root provider registry and presentation logic; CI tool pinning; tests, docs and traceability. No Deezer code or network call; no UI (`deezly-ui` stays the empty binary); no audio decoding (`deezly-audio` stays empty); no Keychain code (`deezly-keychain` stays empty); no real audio files.
- New dependencies (all allowed by ADR 0011 and listed in `docs/research/2026-12-27-rust-dependencies.md`; exact versions and feature flags re-verified at implementation time per R2): `thiserror` 2.0.24, `async-trait` 0.1.95, `serde` 1.0.230, `serde_json` 1.0.157, `tokio-util` 0.7.20 (`CancellationToken`, ADR 0003; no async runtime in the domain) (domain); `rusqlite` 0.44.0 with `bundled`, `directories` 6.0.0, `uuid` 1.30.0 (store); `tempfile` 3.27.0, `proptest` 1.12.0, `tokio` 1.55.0 with `test-util` (dev/test only). Each dependency is justified in the PR that adds it; `Cargo.lock` is committed.
- Non-goals: lyrics, radio, metadata cache (REQ-503, ADR 0008 — scheduled in ROADMAP M4), library folders and tag reading (`lofty`, M3), real file streams (M3), audio pipeline (M4), UI (M4), Deezer provider (M3).

### Increments (one branch and pull request each; conventional commits with body, refs and DCO sign-off)

1. **Domain types, errors, capabilities and ports** (`deezly-domain`)
   - Entities and identifiers: `Track`, `Album`, `Artist`, `Playlist` (and `PlaylistSummary`), `SearchItem`, opaque newtype IDs; `AudioQuality`, `RateBudget`, `AuthKind`; `Support` (`Supported`, `Unsupported`, `Conditional(Condition)`) and the fixed 12-field `Capabilities` value; `Page<T>` and opaque `Cursor`; `AudioSource` (length, seekability, ranged async read).
   - Closed `ProviderError` (Network, AuthExpired, RateLimited with optional retry_after, Unavailable, Unsupported, InvalidContent) preserving the cause chain; `MusicProvider` object-safe async port with the method groups of ADR 0006 (`capabilities`, `rate_budget`, `authenticate`, `account`, `search`, `artist`, `album`, `track`, `playlist`, `account_playlists`, `playlist_create`, `playlist_update`, `playlist_delete`, `favourites`, `set_favourite`, `resolve_audio`, `lyrics`); every async operation takes a `CancellationToken` (tokio-util 0.7.20, ADR 0003); `CredentialStore` port; local persistence ports (`LocalPlaylistStore`, `QueueSnapshotStore`).
   - Tests: unit tests for error mapping and cause preservation (each variant), capability consistency, support/condition helpers, cursor scoping, `Page` invariants.
2. **Domain rules: queue, playback state, search, playlists, favourites** (`deezly-domain`)
   - Queue: add, remove, reorder, clear, shuffle toggle, repeat mode; invariants (no track lost or duplicated, current track consistent); repeat and shuffle behaviour fixed and tested.
   - Playback state machine: play, pause, resume, seek, skip next/previous, stop; explicit states and transitions; invalid transitions return typed errors.
   - Search state: query, next page, end, empty, error; pagination bounded against cursor loops.
   - Local playlists: create, rename, delete, add/remove/reorder tracks; local favourites; queue snapshot document (versioned JSON: items, current index, position ms, shuffle, repeat).
   - Tests: unit tests for each rule; proptest properties: queue operations never lose or duplicate a track, shuffle is a permutation, reorder preserves items, queue snapshot round-trip, pagination walk visits each item once and terminates; invalid-input cases.
3. **Store: schema version 1, playlists and queue snapshot** (`deezly-store`)
   - SQLite via `rusqlite` (bundled) with `PRAGMA journal_mode = WAL`, `foreign_keys = ON`, `synchronous = NORMAL`, `busy_timeout = 5000`; schema version 1 limited to the tables M2 uses (`local_playlists`, `local_playlist_tracks`, `queue_snapshot`); migrations by `PRAGMA user_version` in transactions; other ADR 0009 tables (`settings`, `library_folders`, `library_tracks`, `local_favourites`, `metadata_cache`) arrive by migration with their features; database in Application Support via `directories` (`app.deezly.music`), file mode 0600. ADR 0009 places the exact columns at M1 and no store code existed at M1: the slip is recorded as D10 in `docs/verification/m1-report.md`.
   - Implement `LocalPlaylistStore` and `QueueSnapshotStore` ports; corrupt store detection (`quick_check`, not-a-database) and quarantine to `deezly.db.corrupt-<UTC timestamp>` with side files, fresh database, unrelated files untouched; unreadable queue snapshot discarded alone; write failure (for example read-only database) rolls back and returns a typed error; connection stays usable (REQ-501, REQ-504).
   - Tests (tempfile, no real user directory): pragmas, migration/version handling (including newer-version refusal), playlist CRUD and ordering round-trip, queue snapshot round-trip and save/load semantics, corrupt file quarantine, unreadable snapshot, write failure; store actor off the UI thread per ADR 0003/0009.
4. **Fake provider and shared contract suite** (`deezly-provider-fake`, `deezly-provider-contract`)
   - Fake provider: deterministic in-memory catalogue (artists, albums, tracks, playlists), search, favourites, pagination with small page size, in-memory `AudioSource`, capability profile (Supported for catalogue, search, playback, playlists, favourites, quality, pagination; authentication none; rate budget none; Lyrics and Radio Unsupported), fault hooks (`Timeout`, `RateLimit` with retry-after, `AuthExpired`, `InvalidContent`, failure at stream resolve).
   - Contract suite library implementing the seven ADR 0006 cases: capability consistency (unsupported returns Unsupported with zero I/O), error mapping and cause preservation, pagination (full walk, empty, foreign cursor), cancellation (cancelling the token or dropping an in-flight call stops work promptly), stream contract (length, seekability, ranged reads, end of stream), fault-injection cases, no panic on malformed identifiers or empty queries.
   - Tests: contract suite passes against the fake provider in CI (nextest); unit tests for fake pagination and faults.
5. **Second local/test provider, registration and presentation logic** (`deezly-provider-local`, `deezly-app`)
   - Second provider in `deezly-provider-local`: minimal `FixtureProvider` test double (synthetic in-memory catalogue and read-only in-memory stream, no file-system access, no user data; different capability profile: no authentication, no rate budget, no account playlists or favourites, no lyrics, no radio; local playlists handled by the app/store). Its module is documented as the M2 test double; M3 replaces its internals with the real file-backed local provider (REQ-204) without changing the domain or the interface. Real folder indexing and tag reading via `lofty` stay in M3.
   - Registration follows ADR 0002 rule 4: the provider crate, one dependency line in `deezly-app/Cargo.toml` and one entry/constructor in `deezly-app/src/providers.rs`. Evidence for AGENT.md §7.A: the registration commit diff touches only `crates/deezly-provider-local/`, `crates/deezly-app/Cargo.toml`, `crates/deezly-app/src/providers.rs` and tests; `deezly-domain` and `deezly-ui` sources are unchanged; the `cargo metadata` dependency-rule test proves the compile-time boundary directions.
   - `deezly-app`: provider registry (`providers.rs`) with fake and local provider entries; presentation-logic module deriving action availability, disabled/hidden actions with localisation-key reasons, quality options filtered by declared and entitled qualities, and error variants mapped to localisation keys; no egui dependency.
   - Tests: contract suite passes against the second provider; `cargo metadata` dependency-rule test in `deezly-app` (domain depends on no deezly crate and no I/O/runtime/HTTP/DB/UI; providers depend only on domain; no provider reachable from `deezly-ui`; no UI crate from libraries; provider registration only in `deezly-app/src/providers.rs`); presentation-logic tests for REQ-106, REQ-307 (unsupported or unentitled hidden with explanation) and each `ProviderError` variant; registration test listing both providers.
6. **CI tool pinning, test gate and close-out**
   - Pin `cargo-deny` 0.22.3, `cargo-nextest` 0.9.154 and `gitleaks` 8.30.1 (decision M1-R3) with a verified method: official release binaries for `aarch64-apple-darwin` with recorded SHA-256 checksums, or `cargo install --version <x> --locked` if no verified binary exists; source and checksum verified at implementation time (R2) and recorded in the workflow comments and `docs/research/`. Versions match ADR 0012, `README.md` and `CONTRIBUTING.md`.
   - Remove `--no-tests=pass` from `ci.yml`, `min-os.yml`, `README.md` and `CONTRIBUTING.md`; nextest fails when no test runs; measure clean `ci` duration and keep it inside the 20-minute timeout.
   - Update `README.md` (status, test commands), `CONTRIBUTING.md`, `docs/verification/traceability.md` (concrete test identifiers, statuses and milestone alignment: REQ-503 to M4 per ROADMAP), `CHANGELOG.md`, `ROADMAP.md` (M2 ready to close — to ratify), `STATE.md`, and write `docs/verification/m2-report.md` (exit criteria, evidence, deviations, risks, next action).

### Acceptance criteria (ROADMAP.md M2 + decisions)

1. ROADMAP M2 exit criteria 1–5 demonstrated with evidence in `docs/verification/m2-report.md` and concrete tests in `traceability.md`.
2. Every domain rule has unit tests; queue, shuffle, reorder, queue-snapshot round-trip and pagination walk have property tests; store persistence and fault tests run on temporary databases.
3. Contract suite passes for both providers; the second-provider registration diff touches only its crate, one dependency line in `deezly-app/Cargo.toml`, the registry entry and tests; the `cargo metadata` dependency-rule test passes.
4. Presentation-logic tests show unsupported or unentitled capabilities hidden or disabled with a reason; each `ProviderError` variant maps to a localisation key.
5. CI passes on macOS arm64 with no real network access and no real credentials; `cargo deny` accepts every new dependency.
6. CI check tools are pinned to the ADR 0012 versions and `--no-tests=pass` is removed (M1-R3).

### Expected evidence

- CI run URLs and nextest test counts for each PR and for `main`; `cargo metadata` dependency-rule test output; contract suite results for fake and local providers; store fault-injection results; `cargo deny` output; pinned tool versions printed in the CI log; `docs/verification/m2-report.md`; updated traceability table.

### Risks and open points

- New dependencies and features are verified again at implementation time (version, licence, rust-version ≤ 1.101.0); any licence outside ADR 0011 stops the increment (R3).
- Pin method: prebuilt binaries need recorded SHA-256 checksums; `cargo install` is slower on the 3-core runner; choose at increment 6 and measure the clean run.
- ADR 0009 slip: exact schema columns move from M1 to M2 (D10); schema version 1 covers only the M2 tables and later tables use migrations.
- SQLite writes stay off the UI and runtime worker threads (ADR 0003/0009); M2 tests the store actor contract directly.
- Cancellation tests must be deterministic without randomness (paused time or controlled future).
- Scope guard: the local provider is a fixture-backed test double only; `lofty`, library folders, metadata cache and real file streams stay in M3–M4; no Deezer code. Any change to the domain contract beyond ADR 0006 concepts stops and is reported (R3, R12).
- No M2 code is written before the maintainer validates this plan.

## Session log

### 2026-12-26 — Session 1 — Phase 0 (G0)

- Read `AGENT.md`; checked environment (macOS 27.2.1, rustc/cargo, git; folder not a git repository).
- Verified Deezer primary sources (terms last updated 2026-10-27, guidelines, FAQ, Community Manager reply 2026-12-19), researched staff statements and legal playback sources.
- Wrote research notes, `docs/compliance/deezer.md`, G0 deliverables (`docs/g0/project-letter.md`, `SPEC.md` 0.1, `docs/g0/decision.md`, `ROADMAP.md`, `docs/g0/report.md`), repository structure and `CHANGELOG.md`. No product code.

### 2026-12-26 — Session 2 — Goal clarification and conflict signal

- Maintainer clarified the goal: remake the Deezer desktop app in Rust, like Spotifast. Researched Spotifast and unofficial Deezer prior art (ARL session, encrypted media URLs, in-memory decryption).
- Wrote `docs/research/2026-12-26-native-clients-prior-art.md` and `docs/g0/goal-clarification.md`; signalled the conflict with AGENT.md R4; added dated addenda to G0 deliverables. No product code.

### 2026-12-26 — Session 3 — Decision D0 and G0 revision

- Maintainer answered D0 with **Option 2** (amend AGENT.md; unofficial Deezer client under guardrails). Amended `AGENT.md` §1, R4, §7.C with dated note.
- Revised deliverables: `SPEC.md` 0.1.1 (48 REQ, 12 NFR; guardrails REQ-206 to REQ-211), `ROADMAP.md` 0.1.1, compliance §3.1/§6, decision dossier §8 (trajectory E), G0 report, goal clarification §8, CHANGELOG.
- Decisions requested: D1 validate G0, D2 paid Deezer account for M3, D3 neutral public name, D4 secondary providers, D5 git init at G0 validation.

### 2026-12-27 — Session 4 — Project relocation and handoff prompt

- Project folder moved to `/Users/sacha/dev/perso/deezly`; the Freebuff entry `~/.config/freebuff-desktop/local-projects/34d17966-deaf-4c60-bb05-25b38ae9b756` is a symlink to it (do not delete; reopening the project in Freebuff is required if it moves again).
- Added `RESUME_PROMPT.md` (removed in session 5; `STATE.md` is the resume point). No deliverable content or decision changed.

### 2026-12-27 — Session 5 — G0 validation, git initialisation, Phase 1 (G1)

Maintainer request: « valide G0 et fais G1 ».

Done:

- **G0 validated (D1)** and closed; recorded in `docs/g0/report.md` §7.
- **D5 executed**: `git init -b main`; local identity `Sacha <99119244+agecode-debug@users.noreply.github.com>` (changed in session 6); branch `docs/phase-0-g0`; commit `0fc25b8` (`docs(g0): add phase 0 deliverables and gate report`, 17 files, `.gitignore` included); `main` and `docs/phase-0-g0` at the same commit; branch `docs/phase-1-g1` created for this phase. No remote configured; repository stays private until legal advice.
- Re-verified Deezer primary pages on 2026-12-27 before G1: developer terms HTTP 200 ("Last updated: 27 October 2026"), FAQ HTTP 200, audio quality tiers 128/320/1411 kb/s, HiFi web player up to 24-bit/192 kHz (2026-10-14). Recorded in `docs/compliance/deezer.md` §8; classifications unchanged.
- Wrote five research notes dated 2026-12-27: `ui-stack-and-macos-integration`, `rust-dependencies`, `audio-stack`, `platform-distribution-ci`, `deezer-unofficial-interface`.
- Built and ran two isolated spikes in `spikes/` (not product code):
  - `ui-smoke` (eframe `=0.38.1`, wgpu, AccessKit, system fonts): release build succeeds, binary 14,883,344 bytes (14.2 MiB) arm64 Mach-O, 399 packages in `Cargo.lock`. API drift found: `eframe::App::ui(&mut self, ui, frame)` replaces `update`; `CentralPanel::show` takes `&mut Ui`.
  - `stack-smoke` (Symphonia 0.6.1, cpal 0.18.2, rtrb 0.4.1, rusqlite 0.44.0, security-framework 3.7.0, reqwest 0.13.5, tokio 1.55.0, async-trait, md-5, blowfish/cbc, zeroize): **10/10 tests pass** (MD5 vector, synthetic Blowfish-CBC round-trip, synthetic WAV decode, silent cpal stream 2 ch/48 kHz/Default buffer, SQLite `user_version`, Keychain set/read/delete round-trip with throw-away service, reqwest client build, async-trait + cancellation, rtrb, zeroize). API findings: cpal needs `HostTrait`/`DeviceTrait` in scope and takes `StreamConfig` by value; `generic_password` takes `PasswordOptions`.
  - Results: `docs/research/2026-12-27-prototypes.md`. No network request to Deezer; no GUI launched.
- Wrote ADRs **0001–0015**, all status **Proposed**: 0001 Rust 1.101.0 and MSRV policy; 0002 workspace and crate boundaries (10 crates); 0003 Tokio runtime, supervisor actor and audio pipeline concurrency; 0004 egui/eframe 0.38.1 UI and macOS integration; 0005 Symphonia + cpal audio engine; 0006 provider contract and capability model; 0007 authentication and Keychain; 0008 cache policy (bounded metadata cache, no audio/images on disk); 0009 SQLite local storage; 0010 no telemetry, local redacted logs; 0011 license MIT OR Apache-2.0 and dependency allowlist; 0012 tests, benchmarks and CI (`macos-26` arm64); 0013 packaging, ad-hoc signing, sandbox, no updater; 0014 macOS 15+ arm64 only; 0015 unofficial Deezer provider under guardrails.
- Wrote `docs/verification/nfr-budgets.md` (budgets NFB-01 to NFB-13, reference machine Mac17,3 M5 / macOS 27.2.1, `DEEZLY_MEASURE=1` harness, tools, protocols P1–P8, status: nothing measured except the 14.2 MiB spike baseline).
- Wrote `docs/security/threat-model.md` (assets, adversaries, surfaces, 22 threats with mitigations, residual risks, verification map).
- Updated `SPEC.md` to **0.2** (consolidated capability matrix with Deferred/Unsupported statuses, NFR budgets quantified, target architecture §10; still 48 REQ, 12 NFR), `ROADMAP.md` to **0.2** (G0 closed, G1 awaiting), `CHANGELOG.md`, `docs/g0/report.md` §7, `docs/compliance/deezer.md` §8.
- Wrote `docs/g1/report.md` (G1 gate dossier, AGENT.md §11 format) and this STATE.
- No product code written; no secret, key or real credential used.

Key verified facts (session 5):

- Latest stable Rust 1.101.0 (2026-12-24); all selected crates have `rust-version` ≤ 1.95. Toolchain 1.101.0 is pinned in ADR 0001 (installed at M1).
- egui/eframe 0.38.1 (2026-12-15, MIT OR Apache-2.0, MSRV 1.95); AccessKit on macOS; known gaps: dead keys (#4439), menu-bar role (#9084), secondary viewports accessibility (#9342).
- cpal 0.18.2 (macOS ≥ 14.2), Symphonia 0.6.1 (MPL-2.0), rubato 5.1.1, rtrb 0.4.1, lofty 0.26.0, rusqlite 0.44.0 (bundled), security-framework 3.7.0, reqwest 0.13.5 (`native-tls`), tokio 1.55.0, cargo-deny 0.22.3, nextest 0.9.154, gitleaks 8.30.1, httpmock 0.9.1.
- macOS 15 is the oldest release still receiving regular security patches in December 2026; macOS 14 only isolated fixes; macOS 27 is Apple silicon only; macOS 26 was the last Intel release.
- GitHub Actions: `macos-26` / `macos-latest` are arm64 (3-core M1, 7 GB); private repo: $12/month included compute, $0.062/min macOS after; public free.
- Deezer stream protection (prior art only, secondary): striped Blowfish-CBC over 2 KB blocks, every third block encrypted, fixed IV, reset per block, MD5 in key derivation; gateway `gw-light.php`, `media.deezer.com/v1/get_url`, public `api.deezer.com`; all "to verify at M3".

Decisions requested from the maintainer at G1 (`docs/g1/report.md` §2):

1. **G1-D1** — Validate the G1 dossier and move ADRs 0001–0015 from Proposed to Accepted. Default: validate as written.
2. **G1-D2** — Approve the project license (MIT OR Apache-2.0) and the dependency license allowlist (ADR 0011). Default: approve.
3. **G1-D3** — Approve macOS 15.0 minimum, arm64 only (ADR 0014). Default: approve.
4. **G1-D4** — Approve packaging: sandboxed `.app` bundle, ad-hoc signature, no notarization and no updater in v1; Developer ID/notarization later by new ADR (ADR 0013). Default: approve.
5. **G1-D5** — Confirm the paid Deezer account for the M3 dated live check only, never committed or logged (G0 decision D2; ADR 0015). Default: provide at M3.

Open questions and blockers:

- G1 validation pending. No product code before G1 validation.
- Carried unchanged from G0 (not re-decided): D3 neutral public name before any public announcement ("Deezly" stays a working name; bundle id `app.deezly.music` stays stable); D4 secondary providers (pending): local library in M3; OpenSubsonic/Subsonic optional later, not scheduled in M3; Audius deferred.
- Repository is local and private; no remote; no public release before legal advice (Q-C6).
- Not verified at G1: runtime UI behaviour, VoiceOver, start/memory/CPU/energy/frame budgets and first sound (no product code; first measurement M4); 120 Hz (no 120 Hz display on the reference machine); launch on a real macOS 15 machine; ad-hoc signing with Hardened Runtime and sandbox on a CommandLineTools-only machine; Keychain item accessibility class in security-framework 3.7.0 and Keychain inside a sandboxed bundle; minimum macOS of egui/eframe; rubato resampling and cpal device-change paths; the entire Deezer live protocol (gateway methods, media URL shape, key location and extraction, fingerprint, decryption layout, listen report timing, quality ids, entitlement fields, expiry signal) — M3 gate with the maintainer's paid account, outside CI; whether a Developer ID membership exists; actual third-party notice tool.
- Risk: if the M3 live check contradicts a guardrail assumption in ADR 0015, work stops and the divergence is reported (R3, R12).

### 2026-12-27 — Session 6 — Commit identity and history hygiene

Maintainer responses to the open-source convention audit: commits use their GitHub account; no AI attribution trailer in commit messages; DCO sign-off stays planned for M1 (ADR 0011).

Done:

- Repository identity set to `Sacha <99119244+agecode-debug@users.noreply.github.com>` (GitHub account `agecode-debug`, noreply address). The global git configuration was not changed.
- Rewrote the three existing commits to remove the `Generated with Freebuff` trailer and use this address: `20ff52d` → `0fc25b8` (Phase 0), `9d2b521` → `709ca10` (G1 dossier), `cca7e70` → `c221718` (G1 audit findings) (hashes after the session 10 rewrite). Messages, trees, and dates are unchanged otherwise; old objects were pruned.
- Updated commit references in `STATE.md`, `CHANGELOG.md`, `docs/g0/report.md`, and `docs/g1/report.md`.
- The uncommitted `README.md` draft is not in the tree; README remains an M1 deliverable (ROADMAP M1 criterion 4).

### 2026-12-27 — Session 7 — Partial G1 answers, license explanation and repository visibility conflict

Maintainer request: summarize ADRs 0001–0015 and explain what the license corresponds to; answers to G1-D3, G1-D4 and G1-D5; answers to the follow-up questions.

Recorded decisions and answers:

- **G1-D3 approved** — macOS 15.0 minimum, arm64 only. ADR 0014 moved from Proposed to Accepted (maintainer decision G1-D3, 2026-12-27).
- **G1-D4 approved** — sandboxed `.app` bundle with four entitlements, ad-hoc signature, no notarization and no updater in v1. ADR 0013 moved from Proposed to Accepted (maintainer decision G1-D4, 2026-12-27).
- **G1-D5 approved** — the maintainer will provide their own paid Deezer account for the M3 dated live check only, never committed or logged.
- **No Apple Developer Program membership** — no Developer ID signing, notarization or Sparkle in v1; the ad-hoc limits of ADR 0013 and G1 report R7 apply. Developer ID stays future work if a membership is obtained (ADR 0013 re-examination condition).
- **No 120 Hz display and no macOS 15 machine** — NFB-09 (120 Hz) stays not measurable; the macOS 15 floor is checked by the deployment target, link inspection and the `macos-15` CI job, not by launching the GUI on macOS 15 (ADR 0014).
- **Repository visibility — conflict raised, not applied** — the maintainer stated twice that the repository will be public ("le dépôt sera public", "Ça sera dépôt public"). This is consistent with AGENT.md §1 ("Le dépôt est public et sert de vitrine d'ingénierie") but conflicts with the dated condition "repository private until legal advice on the unofficial Deezer provider" (G0 report R1 and R5, Q-C6 in `docs/compliance/deezer.md`, ROADMAP M1 criterion 5 and M5 criterion 7, ADR 0012 cost note, ADR 0013 context, ADR 0015 legal and publication section). No rule was changed. Question asked with three options: (a) public after legal advice, as planned (recommended); (b) public now, with the legal and takedown risk accepted in writing and the visibility rules replaced by a new ADR or a dated SPEC.md update (AGENT.md R7; ADR 0013 is Accepted and is not edited) — requires the neutral public name from G0 D3 and the open-source files before public access; CI becomes free on a public repository, so ADR 0012's cost note is revisited; (c) public core repository with the Deezer provider kept out of it (new ADR).
- **G1-D1 and G1-D2 still pending** — the maintainer asked for the summary of ADRs 0001–0015 and a plain-language explanation of the license (MIT OR Apache-2.0, ADR 0011) before approving. ADRs 0001–0012 and 0015 remain Proposed; the G1 gate is not validated; no product code and no M1 work before G1-D1.
- **G0 D3 and D4** — unchanged and still open: D3 neutral public name before any public announcement; D4 secondary providers. The answers "3" and "4" were read as the public-repository statement, not as answers to D3/D4.

Answers given in this session (summary):

- ADRs 0001–0015 summarized one by one (toolchain; workspace; concurrency; interface; audio; provider contract; credentials; cache; storage; telemetry; license; tests and CI; packaging; platform floor; unofficial Deezer provider).
- License explained: dual MIT OR Apache-2.0, at the user's option; permissive licenses allowing use, modification and redistribution with attribution and without warranty; Apache-2.0 adds an express patent licence; separate from the dependency license allowlist enforced by cargo-deny (ADR 0011).

### 2026-12-27 — Session 8 — G1 closure, license approval and public repository decision

Maintainer answers: G1-D1 validated as written; G1-D2 approved; question on legal advice ("quel avis juridique jai pas ca moi ?"); decision to make the repository public immediately without legal advice ("Non on fais public direct, comme spotifast ils ont pas de prblm eux").

Done:

- **G1-D1 validated as written** — G1 dossier validated; ADRs 0001–0012 and 0015 moved to Accepted (ADR 0011 under G1-D1 and G1-D2; 0013 and 0014 were already Accepted under G1-D4 and G1-D3). Gate **G1 closed** (`docs/g1/report.md` §7).
- **G1-D2 approved** — MIT OR Apache-2.0 license and dependency allowlist (ADR 0011 accepted).
- **Repository visibility decided: public immediately, without prior legal advice** — the maintainer has no legal advice and chose "public direct", citing Spotifast. New **ADR 0016** (`docs/adr/0016-public-repository-without-prior-legal-advice.md`) records the dated accepted-risk decision with options, weighted scoring, opening conditions and re-examination conditions; it supersedes the "private until legal advice" clauses in the G0 report, project letter, compliance (Q-C6 and §8), threat model, ROADMAP, SPEC §6 and ADRs 0011, 0012, 0013 and 0015 without editing their technical decisions.
- **Legal advice explained** — a written opinion from a lawyer on the legal risk; not obtained and not required to proceed; it stays open as "not obtained" (`docs/compliance/deezer.md` §9).
- **Spotifast precedent checked against the research note** — Spotifast is a public MIT Rust Spotify client relying on librespot; public unofficial Deezer players exist (deezerd, dzr, open_deez_nuts, DeezPortal, sonora); precedent only, not a legal guarantee. Deezer's 2021 DMCA notice targeted download tools.
- **Opening conditions (ADR 0016)** — AGENT.md §8.4 open-source files (README, LICENSE-MIT, LICENSE-APACHE, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY), neutral public name (G0 D3), full-history secret scan, remote under the maintainer's GitHub account (`gh` CLI authenticated as `agecode-debug`; no remote configured yet). The repository was not opened in this session because the files and the name do not exist yet; the opening is M1 increment 4.
- **Documentation updated**: SPEC 0.2.1, ROADMAP 0.2.1 (G1 closed; M1 and M5 criteria updated; M1 plan awaiting validation), threat model, NFR budgets status, compliance §9, G0 report §8, project letter, G1 report §7, ADRs 0001–0016, CHANGELOG. No product code; no source files; no secret.
- **M1 plan written** (section above): six increments (toolchain and workspace, gates, open-source files, public opening, CI, traceability and bundle); **awaiting maintainer validation**. Required from the maintainer: neutral public name (D3), real contact channel for CODE_OF_CONDUCT and SECURITY, validation of the plan. D4 unchanged (local library in M3; OpenSubsonic optional later; Audius deferred).
- The public-repository decision changes M1 exit criterion 5 and adds the D3 name and contact inputs, so the plan is not auto-validated (AGENT.md §3.2).

### 2026-12-27 — Session 9 — M1 validated, public name Deezly, M1 execution

Maintainer answers: "M1 validé"; "Moi je préfer Deezly"; question on the contact channel ("Comment ca ? tu conseilel quoi ?").

Done:

- **D3 answered: public name "Deezly"** — new ADR 0017 records the dated maintainer decision and the accepted brand/trademark risk (Q-C3); it supersedes the neutral-name condition of ADR 0016 and the neutral-name wording of REQ-211. SPEC 0.2.2, compliance §10, G0 report §9 and G1 report §8 updated. Guardrails unchanged: prominent unofficial notice, no Deezer logo/icon/font, bundle id `app.deezly.music`.
- **M1 plan validated** on 2026-12-27 ("M1 validé"); execution started on branch `chore/m1-skeleton`; `main` was fast-forwarded to the G1 closure commit `23cabda` before branching.
- **Contact channel recommended and defaulted**: `CODE_OF_CONDUCT.md` points to the maintainer's GitHub account `@agecode-debug`; `SECURITY.md` uses GitHub private vulnerability reporting (no e-mail address exposed; a dedicated e-mail alias is the alternative if the maintainer prefers). Replacement with an e-mail address is a one-line change.
- **M1 execution**: Rust 1.101.0 installed; 10-crate workspace skeleton with pinned toolchain, workspace lints (ADR 0012), `.cargo/config.toml` deployment target 15.0, `.config/nextest.toml`; open-source files (README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, LICENSE-MIT, LICENSE-APACHE); `deny.toml`, `.gitleaks.toml`; CI workflows (`ci.yml` on `macos-26`, `min-os.yml` on `macos-15`, `pr-title.yml`); `packaging/Info.plist`, `packaging/entitlements.plist`, `scripts/bundle.sh`; traceability table; verification record `docs/verification/m1-bundle-check.md`. No product feature code; no Deezer request; no secret.
- **Local verification**: build with Rust 1.101.0, fmt, Clippy `-D warnings`, nextest (0 tests, `--no-tests=pass`), doctests, `cargo doc -D warnings`, `cargo deny --locked check`, `gitleaks git` all pass; `scripts/bundle.sh` produces `dist/Deezly.app`, ad-hoc signed with Hardened Runtime and the four entitlements; `otool -l` shows minos 15.0. Details in `docs/verification/m1-bundle-check.md`.
- **Public opening and CI**: repository public at <https://github.com/agecode-debug/deezly>. It was created private so the first pull request could run CI before the open-source files reached `main`, then made public right after the merge, before any announcement (`visibility: PUBLIC` confirmed). PR [#1](https://github.com/agecode-debug/deezly/pull/1) "chore(m1): add workspace skeleton, CI and open-source files": `ci` and `pr-title` pass; merged by rebase (7 commits; `main` at `0c7c54d`; branch deleted). PR [#2](https://github.com/agecode-debug/deezly/pull/2) "docs(m1): record public opening and CI verification": `ci` and `pr-title` pass; merged by rebase (`main` at `b7da99b`; branch deleted). CI runs: PR #1 <https://github.com/agecode-debug/deezly/actions/runs/52117571350>, PR #2 <https://github.com/agecode-debug/deezly/actions/runs/52117863057>, `main` at `0c7c54d` <https://github.com/agecode-debug/deezly/actions/runs/52117679372>, `main` at `b7da99b` <https://github.com/agecode-debug/deezly/actions/runs/52118558790> — all success on `macos-26` (macOS 26.7.3, arm64). Branch protection on `main`: required checks `ci`, `pr-title` and `dco` (added in the close-out pass), pull request required (0 approvals), linear history, no force push, no deletions, enforced for administrators. Private vulnerability reporting enabled (`{"enabled":true}`). Topics: rust, macos, deezer, music, desktop-app; labels and milestones M2–M5 created. The `min-os` workflow was dispatched on `main` (run <https://github.com/agecode-debug/deezly/actions/runs/52120444631>) — success on `macos-15` (macOS 15.8.3, arm64; Rust 1.101.0; 0 tests).
- **M1 exit criteria**: (1) pinned toolchain + buildable workspace ✅; (2) `deny.toml` and `.gitleaks.toml` configured and passing locally and in CI ✅; (3) CI green on macOS arm64 ✅; (4) open-source files exist, contact channel GitHub `@agecode-debug`, changelog updated, README notice and risks, ADR 0016/0017 ✅; (5) pull-request workflow in use (PRs #1 and #2), `main` buildable after merge, public repository opened after a clean full-history secret scan ✅. **M1 ready to close; ratified and closed in session 10 (decision M1-R1)** (report: `docs/verification/m1-report.md`).
- **Close-out pass (2026-12-27, session 9)**: added `docs/verification/m1-report.md` (end-of-milestone report: exit criteria, deviations D1–D9, risks, decisions M1-R1 to M1-R4); replaced `pr-title.yml` with `pr-checks.yml` (`pr-title` + `dco` on every PR commit) and made `dco` a required check; added issue templates, pull-request template, labels (`area: domain|provider|audio|ui|tooling`, `compliance`) and milestones M2–M5; aligned `.config/nextest.toml` with ADR 0012 (`slow-timeout = "60s"`, no termination) and justified each Clippy allow in `Cargo.toml`; fixed stale neutral-name text in SPEC O4/N5, ROADMAP M5, compliance §6/§9/§10, G1 report R8 and G0 report §9; aligned the README notice with ADR 0017 verbatim; corrected STATE gate count, CODE_OF_CONDUCT leading line and the "working name" wording in `m1-bundle-check.md`. Recorded deviations: M1 commits on `main` were one-line subjects without bodies, REQ/ADR references or `Signed-off-by` (resolved in session 10 by the M1-R2 history rewrite; enforced from the next PR onward); CI check tools come from unpinned Homebrew installs (M1-R3); CI installs Rust through `rustup show` because no `dtolnay/rust-toolchain@1.101.0` tag exists; no build cache.

Next action at the end of session 9: the maintainer answers M1-R1 to M1-R4 in `docs/verification/m1-report.md`. Answered in session 10; the current next action is at the end of the session 10 entry.

### 2026-12-27 — Session 10 — M1 ratification, history rewrite, M2 plan

Maintainer answers to `docs/verification/m1-report.md` §2: "M1R4 github seul", "M1R3 oui", "M1R2 Si c'est le plus propre et correct oui", "M1R1 Oui".

Decisions recorded:

- **M1-R1 — M1 ratified and closed** (maintainer decision, 2026-12-27). `ROADMAP.md` M1 status set to Closed by maintainer; `docs/verification/m1-report.md` marked closed.
- **M1-R2 — public history rewritten** (chosen as the cleanest and correct option). At rewrite time the repository had 0 forks, 0 stars and 0 watchers and no issues; it was created on 2026-12-27 at 13:44 UTC. All 20 commits of `main` were rewritten without content changes (commit message and committer identity only): body explaining why, `Refs:` line with REQ/ADR references, `Signed-off-by` on every commit, committer identity `Sacha <99119244+agecode-debug@users.noreply.github.com>`. Trees, author dates and committer dates are unchanged. Branch protection was removed only for the force push and restored unchanged immediately afterward (required checks `ci`, `pr-title`, `dco`; pull request required with 0 approvals; linear history; no force push; no deletions; administrators enforced). Old commits stay reachable through PRs #1–#3 and their CI runs. Mapping (full hashes):

| Pre-rewrite | Rewritten | Subject |
|---|---|---|
| `1cdad1a1c6f83467492fd0a73d3d2b349c5fdd23` | `0fc25b86d9a6e472b90377ad94774f7d60aec9e6` | docs(g0): add phase 0 deliverables and gate report |
| `d83d752ea2e08057ada4817e943948b8dbc5d194` | `709ca105b771cb91a6720fa210015a27d56e84ef` | docs(g1): add phase 1 architecture dossier for gate G1 |
| `06a95f39f189e37c72b3f4b04c271169ff1d6791` | `c221718d9a0d7052994b43e3a59f1c47c1e07597` | docs(g1): fix audit findings in the G1 dossier |
| `abde96ee4202a6d89585862f972e370424859537` | `dfbfb0911196d1a50cfb7c2301362d930a8e2cd7` | docs(state): record session 6 commit identity update |
| `0ae4f6f0210c9cb24323d512961ee0aa68e5d06d` | `40297846fb1b9562b52f1d4c1130bef987a81664` | docs(g1): record partial gate answers and visibility question |
| `dfb1a5e336023b417a77cab4ef7fca9962b79a83` | `23cabdaa29802340ef71989214b3afcaf18964a4` | docs(g1): close gate G1 and record public repository decision |
| `8ff7d45cb3ebc6fbdb4ee20373e19d2225408bc1` | `fb9ebad7443f49b6474745c63d84ad0c5f866b89` | docs(adr): record Deezly as public product name |
| `f811fa2a9478933e3b29b9c8e32fd692067d1662` | `ffb4328700016ec36c621074a27b9edeb1be6ba5` | chore(m1): add pinned toolchain and ten-crate workspace skeleton |
| `e5a78c8fd0fa798ca783eb9c0d4c6e2c497a27a7` | `5740c758f56589de6c35953d5d42db2d1770825a` | chore(m1): add license texts, dependency policy and secret scan config |
| `b7a02ed12bafbcb36efcdb56cafe97bc82c32584` | `6ed7766399628308df7782ff5bfa88780c1945c2` | docs(m1): add open-source project files |
| `b2c19be2b3d1b265b10d0dac611c2c28bb6a1be7` | `f226ea3b78486daf7b6321344879828292e7cebf` | chore(m1): add CI workflows, bundle script and verification records |
| `57ac985de1ade9c66760a3301c45b80ba67fb949` | `77b46136aadec73f2968bcd2f3fce012a980a7cd` | docs(state): record M1 validation and execution progress |
| `d72967147820cb87f22fc94eab36e94ab1373613` | `0c7c54d47be63f0008c4313004065ea2ead25241` | docs(readme): add CI workflow badge |
| `6067507b1673a912d709a56d63319678c8fb32ee` | `b7da99b31eb7b4dd724af5caa0cba79182ae3db3` | docs(m1): record public opening and CI verification |
| `9c86af7edbd6ab5bff7890209f8733b9a09195ce` | `81bb5a77bee005051ab2ce8f3e54ba60db023a3f` | ci(m1): enforce DCO sign-off and align nextest CI profile |
| `9387c3317b3fe3e0a28f0ddc0c16135a6cac9ecd` | `2f6214bace9412c99c6c6e65701321e0c7646d3c` | chore(lint): justify documented Clippy allows |
| `25b76109439fc972c4d67b6f00d9dc56f111b4bd` | `2b09d62f5251f52ede0e04d6125551c0e6e4974b` | docs(m1): align name, notice and status wording with ADR 0017 |
| `1f3d3c21da75730690e71c17c691d64a675f2f42` | `c8232316bb3b0dc59ebcff2ac24f07baa8d34171` | docs(github): add issue and pull request templates |
| `59efcd4892f6fb1f5a0a7e0915de13d4939a6e7c` | `c3d454f866172ed9e6b99999daed8a2a7b0d02aa` | docs(m1): add closing report and record close-out evidence |
| `87e674bd08161519adfcc5993dc6795caa86e95b` | `a120980eda8c425b494cc903f806e76a6ea1ef3a` | docs(m1): record successful min-os run on macOS 15 |

Checks: local DCO-style loop confirms a body, `Refs:` and `Signed-off-by` on all 20 commits; full-history `gitleaks git` passes; CI run [52125687534](https://github.com/agecode-debug/deezly/actions/runs/52125687534) passes on the rewritten `main` (`a120980`). Record: `docs/verification/m1-bundle-check.md` section "History rewrite".

Closure PR [#4](https://github.com/agecode-debug/deezly/pull/4) merged by rebase (`main` at `1b64804`); CI run [52127291502](https://github.com/agecode-debug/deezly/actions/runs/52127291502) passes on `main`. Consistency fixes (D10 recorded, M2 plan refined with cancellation tokens, schema scope and second-provider evidence) follow in a separate pull request.
- **M1-R3 — CI tool pinning deferred to M2** ("oui" read as the recommended default): deviation D3 is accepted for M1; `cargo-deny` 0.22.3, `cargo-nextest` 0.9.154 and `gitleaks` 8.30.1 are pinned at M2 (plan increment 6).
- **M1-R4 — GitHub only**: `@agecode-debug` for conduct and GitHub private vulnerability reporting for security are the only contact channels; no dedicated e-mail alias.
- **Documentation updated**: `docs/verification/m1-report.md` (closed; outcomes; D6 resolved; D3 accepted for M1), `ROADMAP.md` 0.2.3 (M1 closed; M2 plan awaiting validation), `SPEC.md` 0.2.3 (M1 closure recorded, no requirement change), `CHANGELOG.md`, `README.md`, `docs/verification/m1-bundle-check.md`, `docs/verification/traceability.md`, `docs/g0/report.md`, `docs/g1/report.md`; commit hashes in earlier entries updated to the rewritten history.
- **M2 plan written** (section "M2 execution plan" above) and submitted for maintainer validation; no M2 code written before the maintainer answers.
- No product code, no network request, no secret.

Next action: the maintainer validates the M2 plan (or requests changes); after validation, execute M2 increment 1 on a `feat/` branch with a pull request. D4 (secondary legal providers) can be answered at M3 at the latest.

### 2026-12-27 — Session 11 — M2 execution (increments 1–6), M2 ready to close — to ratify

Maintainer request: « Je valide » — validation of the M2 plan written in session 10. No maintainer decision was requested or taken in this session beyond that validation; milestone closure is pending (M2-R1, M2-R2 in `docs/verification/m2-report.md` §2).

Done:

- **Increment 1 — PR [#6](https://github.com/agecode-debug/deezly/pull/6) "feat(domain): add domain types, errors, capabilities and provider ports"**, merged by rebase (`main` at `d8c42d3`); CI run [52133212781](https://github.com/agecode-debug/deezly/actions/runs/52133212781) success; 18 tests. `deezly-domain`: identifiers, catalogue models, `Capabilities` (twelve fixed capabilities, `Support`, `Condition`), `Page`/`Cursor`, `AudioQuality`/`RateBudget`/`AuthKind`, closed `ProviderError` with causes and `cancelled()`, `MusicProvider` port with `CancellationToken` on every async method, `AudioSource`/`AudioReader` ranged reads, `CredentialStore`/`SecretBytes` (ADR 0007), local playlist and queue-snapshot ports, `QueueSnapshot`/`QueueItem` document. Workspace dependencies added: async-trait 0.1.95, serde 1.0.230 (derive), serde_json 1.0.157, thiserror 2.0.24, tokio-util 0.7.20 (no default features), zeroize 1.9.2.
- **Increment 2 — PR [#7](https://github.com/agecode-debug/deezly/pull/7) "feat(domain): add queue, playback, search, playlist and favourites rules"**, merged by rebase (`main` at `b6a48e9`); CI run [52134880521](https://github.com/agecode-debug/deezly/actions/runs/52134880521) success; 48 domain tests. Queue (Fisher–Yates shuffle with SplitMix64 seed, repeat modes, snapshot), strict playback state machine, `SearchState` (dedup by `SearchItem::key`, cursor-loop detection, page bound 100, typed error state), playlist rules (trimmed title ≤ 100 chars, no control characters, add/remove/reorder), favourites. Dev-only proptest 1.12.0; committed regression seeds `crates/deezly-domain/proptest-regressions/{queue,search}.txt`.
- **Increment 3 — PR [#8](https://github.com/agecode-debug/deezly/pull/8) "feat(store): add SQLite schema v1, playlist store and queue snapshot"**, merged by rebase (`main` at `7ce9d9d`); CI run [52135438858](https://github.com/agecode-debug/deezly/actions/runs/52135438858) success; 15 store tests, 63 workspace tests. `deezly-store`: store actor on a dedicated `deezly-store` thread with a bounded queue of 64 requests; SQLite via rusqlite 0.44.0 (bundled), directories 6.0.0, uuid 1.30.0 (v4), dev tempfile 3.27.0 and tokio 1.55.0; schema version 1 with `local_playlists`, `local_playlist_tracks` (PK `(playlist_id, track_id)`, unique `(playlist_id, position)`, cascade) and `queue_snapshot`; WAL, `foreign_keys`, `synchronous = NORMAL`, `busy_timeout`; database under `BaseDirs::data_dir().join("app.deezly.music")`, file 0600 and directory 0700; corrupt-store quarantine to `deezly.db.corrupt-<epoch>` with `-wal`/`-shm` while the failing connection is open; unreadable snapshot discarded alone; write failure rolls back. ADR 0009 schema slip from M1 (D10) resolved as deviation M2-D3.
- **Increment 4 — PR [#9](https://github.com/agecode-debug/deezly/pull/9) "feat(providers): add fake provider and shared contract suite"**, merged by rebase (`main` at `0841f80`); CI run [52136450398](https://github.com/agecode-debug/deezly/actions/runs/52136450398) success on attempt 2 (first attempt cancelled after 15 minutes without runner acquisition; GitHub macOS arm64 capacity annotation); 15 tests (13 fake unit + 2 contract), 78 workspace tests. `deezly-provider-contract` (`run_contract`, `run_fault_contract`, `ContractFixtures`, `FaultSpec`, `ContractError`; async functions returning typed errors, no assertions in the library); `deezly-provider-fake` (deterministic in-memory catalogue, page size 2, `fake:<offset>` cursors, synthetic 512-byte seekable streams, playlists/favourites, fault hooks Timeout/RateLimit/AuthExpired/InvalidContent/StreamFailure) passes the shared contract and the fault contract. Dependencies: contract adds thiserror and tokio-util; fake adds async-trait and tokio-util with dev contract and tokio.
- **Increment 5 — PR [#10](https://github.com/agecode-debug/deezly/pull/10) "feat(app): register fake and local providers with presentation logic"**, merged by rebase (`main` at `41d577a`); PR CI run [52139273156](https://github.com/agecode-debug/deezly/actions/runs/52139273156) success on attempt 2 (first attempt cancelled after 15 minutes without runner acquisition); 99 workspace tests. `deezly-provider-local` `FixtureProvider` (synthetic read-only in-memory catalogue, page size 2, `local:<offset>` cursors, 384-byte synthetic streams, quality `local-source` lossless; playlist/favourites/lyrics/radio/rate-budget/auth unsupported) passes the shared contract. `deezly-app`: `providers.rs` registry (fake, local; the only construction site), `presentation.rs` (`ActionState::{Enabled, Disabled{reason_key}, Hidden{reason_key}}`, `action_state`/`action_availability`, `visible_qualities` by declared and entitled tiers, `error_message_key` for all `ProviderErrorKind` variants; no egui), `tests/dependency_rules.rs` (six `cargo metadata` tests), `tests/providers.rs` (registration). Second-provider proof: commit `41d577a` touches only `crates/deezly-provider-local/`, one dependency line per provider in `crates/deezly-app/Cargo.toml`, the registry entry and app tests; `deezly-domain` and `deezly-ui` unchanged. Deviation M2-D2: fake and local registered in the same PR because the registry did not exist before.
- **Increment 6 — PR [#11](https://github.com/agecode-debug/deezly/pull/11) "ci(m2): pin check tools and close out M2 documentation"** (branch `feat/m2-ci-closeout`), merged by rebase (two commits on `main`: `c1f0303` CI pinning and `49a0620` documentation); PR CI run [52155948135](https://github.com/agecode-debug/deezly/actions/runs/52155948135) success on head `932d572` (job 1 m 0 s; 99 tests passed; earlier run [52142725763](https://github.com/agecode-debug/deezly/actions/runs/52142725763) on the same head also passed; four attempts on the intermediate docs-only commit `82acdbb` were cancelled by runner capacity and the branch was returned to the green head `932d572`, see `docs/verification/m2-report.md` §3.1). `scripts/install-check-tools.sh` downloads cargo-deny 0.22.3, cargo-nextest 0.9.154 and gitleaks 8.30.1 from official GitHub releases with SHA-256 verification (checksums and source URLs in `docs/research/2026-12-27-rust-dependencies.md` §5; cargo-nextest has no aarch64-only macOS asset, verified universal tarball used, deviation M2-D1); `ci.yml` and `min-os.yml` install through the script and print rust/tool versions; `--no-tests=pass` removed from workflows, README and CONTRIBUTING; `README.md` status, `CHANGELOG.md`, `ROADMAP.md` 0.2.5, `STATE.md`, `docs/verification/traceability.md` 1.2 and `docs/verification/m2-report.md` written. Local verification of the final tree: fmt, clippy `-D warnings`, nextest 99 passed, doctests, rustdoc, `cargo deny --locked check` (advisories/bans/licenses/sources ok), `gitleaks git` no leaks, pinned tool versions printed (`cargo-deny 0.22.3`, `cargo-nextest 0.9.154`, `gitleaks 8.30.1`). CI log of run 52142725763 confirms `OK` checksums, prints `rustc 1.101.0`, `cargo 1.101.0`, `cargo-deny 0.22.3`, `cargo-nextest 0.9.154` (host `aarch64-apple-darwin`), `8.30.1` and `99 tests run: 99 passed, 0 skipped`; the `ci` job took 1 m 12 s after about 5 m 05 s of queue wait. The final PR #11 run [52155948135](https://github.com/agecode-debug/deezly/actions/runs/52155948135) passed in 1 m 0 s. `min-os.yml` was updated but not dispatched in M2.

Deviations recorded in `docs/verification/m2-report.md` §4: M2-D1 nextest universal macOS asset; M2-D2 combined first registry; M2-D3 schema v1 limited to M2 tables (resolves M1 D10); M2-D4 local provider is an in-memory fixture until M3; M2-D5 no build cache and hosted macOS arm64 runner capacity (PR #9 attempt 1, PR #10 attempt 1, the `main` run after PR #8, four attempts on the intermediate PR #11 evidence commit and PR #12 attempt 1 failed before start; reruns or the returned green head passed).

Checks and evidence: every M2 PR (including the close-out record PR #12, run [52156329269](https://github.com/agecode-debug/deezly/actions/runs/52156329269) success on attempt 2) passed `ci` (macos-26 arm64), `pr-title` and `dco`; each was merged by rebase with branch deleted; the `main` CI run after the PR #11 merge is [52156091397](https://github.com/agecode-debug/deezly/actions/runs/52156091397) success (head `49a0620`, 18:58:18–18:59:07 UTC) and the final `main` run after PR #12 is [52159363609](https://github.com/agecode-debug/deezly/actions/runs/52159363609) success (head `10928ec`, 19:24:48–19:26:04 UTC). Test distribution: domain 48, store 15, fake 15, local 8, app 13 = 99. No Deezer code, no network access, no real credential, no UI/audio/Keychain feature code; no ADR changed; no secret in history. Full evidence, exit criteria mapping and decisions M2-R1/M2-R2: `docs/verification/m2-report.md`.

Close-out record — PR [#12](https://github.com/agecode-debug/deezly/pull/12) "docs(m2): record final M2 close-out evidence", merged by rebase (`main` at `10928ec`); PR CI run [52156329269](https://github.com/agecode-debug/deezly/actions/runs/52156329269) success on attempt 2 (head `3c4dcec`, job 1 m 0 s; attempt 1 cancelled before starting by runner capacity); final `main` CI run [52159363609](https://github.com/agecode-debug/deezly/actions/runs/52159363609) success (head `10928ec`, 19:24:48–19:26:04 UTC). It records the PR #11 merge commits `c1f0303` and `49a0620`, the final PR #11 CI run [52155948135](https://github.com/agecode-debug/deezly/actions/runs/52155948135), the runner-capacity retries and the `main` run [52156091397](https://github.com/agecode-debug/deezly/actions/runs/52156091397) after PR #11; no code change.

Next action: the maintainer answers M2-R1 (ratify and close M2) and M2-R2 (write the M3 plan for validation) in `docs/verification/m2-report.md` §2. M2 stays "Ready to close — to ratify" until then; after closure, write the M3 plan (Deezer provider under ADR 0015 guardrails and local file-backed provider) and submit it for validation before any M3 code.
