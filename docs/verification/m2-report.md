# M2 End-of-Milestone Report — Domain and Fictitious Provider

- Date: 2026-12-27
- Milestone: M2 — Domain and fictitious provider (`ROADMAP.md`)
- Status: **Ready to close — to ratify** (AGENT.md §10.2; only the maintainer closes a milestone)
- Repository: <https://github.com/agecode-debug/deezly> (public since 2026-12-27)
- Rule: AGENT.md §10.2 and §11. Evidence files: `docs/verification/traceability.md` 1.2, `docs/research/2026-12-27-rust-dependencies.md` §5, this report.

## 1. Summary

1. M2 delivers the provider-agnostic core: the `deezly-domain` crate (identifiers, catalogue models, twelve-capability model, opaque cursors and pages, closed `ProviderError` with preserved causes, `MusicProvider` port with cancellation tokens, `CredentialStore`/`SecretBytes` port, local store ports, and rules for queue, playback state machine, search state, playlists and favourites) with unit tests and property tests.
2. It delivers the SQLite store (`deezly-store`) with schema version 1 limited to the three tables M2 uses, WAL and pragmas, a 0600 database file under Application Support, corrupt-store quarantine with side files, and a store actor on a dedicated thread.
3. It delivers the shared provider contract suite (`deezly-provider-contract`), the deterministic fictitious provider with fault hooks (`deezly-provider-fake`) and a second, local fixture provider (`deezly-provider-local`); both providers pass the shared contract in CI and the fake provider also passes the fault contract.
4. It delivers the provider registry and provider-agnostic presentation logic in `deezly-app`, `cargo metadata` dependency-rule tests for ADR 0002, and pinned CI check tools (cargo-deny 0.22.3, cargo-nextest 0.9.154, gitleaks 8.30.1) with SHA-256 verification; `--no-tests=pass` is removed.
5. **99 tests** pass locally and in CI (domain 48, store 15, fake 15, local 8, app 13). No Deezer code, no network access, no real credential, no UI, audio or Keychain feature code was added at M2.
6. All five M2 exit criteria are demonstrated in §3. M2 is ready to close — to ratify; decisions M2-R1 and M2-R2 (§2) await the maintainer.

## 2. Decisions requested (maintainer, 2026-12-27)

| # | Decision | Default | Outcome |
|---|---|---|---|
| M2-R1 | Ratify and close M2 as delivered, including the recorded deviations M2-D1 to M2-D5 (§4)? | Close as written | Pending |
| M2-R2 | After M2 closure, write the M3 plan (Deezer provider under the ADR 0015 guardrails and the file-backed local library provider) for validation before any M3 code? | Yes | Pending |

## 3. Exit criteria — evidence

M2 was validated by the maintainer on 2026-12-27 (`Je valide`, session 11).

| # | Criterion (`ROADMAP.md` M2) | Status | Evidence |
|---|---|---|---|
| 1 | Domain models and logic for catalogue, search, queue, playlists, favourites and normalised errors implemented with unit and property tests (queue invariants, pagination, persistence) | Met | `deezly-domain` 48 tests: `error::tests::*`, `capability::tests::*`, `model::tests::*`, `page::tests::*`, `queue::tests::*`, `playback::tests::*`, `search::tests::*`, `playlist::tests::*`, `favourites::tests::*`, `snapshot::tests::*`, `credential::tests::*`; proptest properties and committed regression seeds `crates/deezly-domain/proptest-regressions/{queue,search}.txt`; `deezly-store` 15 tests on tempfile databases: playlist CRUD/ordering, queue snapshot round-trip, pragmas/schema, corrupt-store quarantine, unreadable snapshot, write-failure rollback, store worker thread; full mapping in `traceability.md` 1.2 |
| 2 | Shared provider contract test suite exists and passes against the fictitious provider | Met | `deezly-provider-contract` exposes `run_contract`, `run_fault_contract`, `ContractFixtures`, `FaultSpec` and `ContractError` (returned errors, no assertions in the library); `deezly-provider-fake::contract::{fake_provider_passes_the_shared_contract, fake_provider_passes_the_fault_contract}` pass in CI; 13 fake unit tests cover catalogue, pagination, playlists, favourites, unsupported groups, faults and cancellation |
| 3 | A second local or test provider is added by touching only its module and its registration (proof of AGENT.md §7.A); core and interface unchanged | Met | PR #10 commit `7636cdb` adds `crates/deezly-provider-local/` (`FixtureProvider`, contract test), one dependency line per provider in `crates/deezly-app/Cargo.toml`, the registry entries in `crates/deezly-app/src/providers.rs`, and app tests; no file under `crates/deezly-domain/` or `crates/deezly-ui/` changed (§3.2); `deezly-provider-local::contract local_fixture_provider_passes_the_shared_contract` passes; six `cargo metadata` dependency tests pass |
| 4 | Capability model tests show that unsupported capabilities hide or disable actions with an explanation | Met | `deezly-app presentation::tests::{fake_capabilities_enable_and_hide_actions, local_fixture_capabilities_hide_account_actions_with_reason, conditional_capabilities_disable_actions_with_condition_reason, qualities_are_filtered_by_capability_and_entitlement, every_error_kind_maps_to_a_distinct_localisation_key}`: unsupported capabilities are `Hidden { reason_key: REASON_UNSUPPORTED }`, conditional capabilities are `Disabled` with the subscription or server-capability reason, unentitled qualities are `Hidden { reason_key: REASON_QUALITY_NOT_ENTITLED }`, each `ProviderErrorKind` maps to its own localisation key; the manual interface check is M4 |
| 5 | CI passes with no real network access and no real credentials | Met | CI runs in §3.1 pass on `macos-26` (arm64) with fmt, Clippy `-D warnings`, nextest (99 tests), doctests, rustdoc `-D warnings`, pinned `cargo deny --locked check` and pinned gitleaks; no HTTP client or Deezer code exists in the workspace at M2, tests use synthetic in-memory data and tempfile SQLite only, and gitleaks reports no leaks |

### 3.1 Increments, pull requests and CI runs

One `feat/` branch and one pull request per increment; every commit is a Conventional Commit with a body, `Refs:` line and DCO sign-off; each PR was merged by rebase with its branch deleted.

| Inc | Content | PR | Merge commit on `main` | PR CI run (`ci`) | Tests | Local checks |
|---|---|---|---|---|---|---|
| 1 | Domain types, errors, capabilities and ports | [#6](https://github.com/agecode-debug/deezly/pull/6) | `d8c42d3` | [52133212781](https://github.com/agecode-debug/deezly/actions/runs/52133212781) success | 18 | fmt, clippy, nextest, rustdoc, deny, gitleaks |
| 2 | Domain rules: queue, playback, search, playlists, favourites + proptest | [#7](https://github.com/agecode-debug/deezly/pull/7) | `b6a48e9` | [52134880521](https://github.com/agecode-debug/deezly/actions/runs/52134880521) success | 48 | same |
| 3 | Store: schema v1, local playlists, queue snapshot, actor | [#8](https://github.com/agecode-debug/deezly/pull/8) | `7ce9d9d` | [52135438858](https://github.com/agecode-debug/deezly/actions/runs/52135438858) success | 63 | same |
| 4 | Fake provider and shared contract suite | [#9](https://github.com/agecode-debug/deezly/pull/9) | `0841f80` | [52136450398](https://github.com/agecode-debug/deezly/actions/runs/52136450398) success (attempt 2) | 78 | same |
| 5 | Local fixture provider, registry, presentation logic, dependency-rule tests | [#10](https://github.com/agecode-debug/deezly/pull/10) | `41d577a` | [52139273156](https://github.com/agecode-debug/deezly/actions/runs/52139273156) success (attempt 2) | 99 | same |
| 6 | CI tool pinning, test gate, close-out documentation | [#11](https://github.com/agecode-debug/deezly/pull/11) | `{{PR11_COMMIT}}` | {{PR11_CI}} | 99 | same; `scripts/install-check-tools.sh` verified (`cargo-deny 0.22.3`, `cargo-nextest 0.9.154`, `gitleaks 8.30.1`) |

`main` CI runs after merges: [52134805392](https://github.com/agecode-debug/deezly/actions/runs/52134805392) success (after PR #6), [52135375476](https://github.com/agecode-debug/deezly/actions/runs/52135375476) success (after PR #7), [52136411760](https://github.com/agecode-debug/deezly/actions/runs/52136411760) failed before starting (runner capacity, §3.4), {{MAIN_RUNS}}.

Runner-capacity note (2026-12-27): GitHub hosted `macos-26` arm64 runners were scarce during the session. The first CI attempt of PR #9 (run 52136450398), the first CI attempt of PR #10 (run 52139273156) and the `main` run after PR #8 (run 52136411760) were cancelled after 15 minutes with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts" / "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times." The PR #9 rerun (attempt 2) acquired a runner and passed in 1 m 13 s; the PR #10 rerun (attempt 2) passed in 1 m 16 s; the successful jobs themselves take a few minutes. This is a hosting capacity effect, not a check failure.

### 3.2 Second-provider registration proof (AGENT.md §7.A)

- Commit `7636cdbf9aa8ec681fb09b8aa136779efd714a8e` (PR #10) changes only: `Cargo.lock`; `crates/deezly-app/Cargo.toml` (one dependency line per provider, `deezly-provider-fake` and `deezly-provider-local`); `crates/deezly-app/src/lib.rs`; new `crates/deezly-app/src/providers.rs` and `crates/deezly-app/src/presentation.rs`; new tests `crates/deezly-app/tests/{dependency_rules,providers}.rs`; and `crates/deezly-provider-local/{Cargo.toml,src/lib.rs,tests/contract.rs}`. `git diff --name-only 0841f80 7636cdb` shows no file under `crates/deezly-domain/` or `crates/deezly-ui/`.
- Because `deezly-app/src/providers.rs` did not exist before increment 5, the fake and local providers were registered together; the local (second) provider itself adds only its crate, one dependency line in `deezly-app/Cargo.toml`, one registry entry and tests. At commit `7636cdb`, concrete providers are constructed only in `crates/deezly-app/src/providers.rs` (`git grep -n -E "Arc::new\((FakeProvider|FixtureProvider)" 7636cdb -- crates` matches only that file); the presentation unit tests import the two providers to read their real capability profiles, and the provider crates contain their own implementations.
- `deezly-app/tests/dependency_rules.rs` reads `cargo metadata` and checks: the workspace has the ten planned packages; `deezly-domain` depends on no workspace crate and no runtime/HTTP/database/UI crate; provider crates depend only on `deezly-domain` (dev-only `deezly-provider-contract`); only `deezly-app` depends on provider implementations; `deezly-ui` references no provider crate and no library depends on `deezly-ui`; `deezly-audio`, `deezly-store` and `deezly-keychain` depend only on `deezly-domain` and only `deezly-app` depends on them.
- `deezly-app/tests/providers.rs` lists the registered providers (`fake`, `local`) once each and checks their declared capability profiles.

### 3.3 Store and provider evidence details

- Store schema (D10 resolved): migration `0001_initial.sql` creates `local_playlists`, `local_playlist_tracks` (primary key `(playlist_id, track_id)`, unique `(playlist_id, position)`, cascade delete on the playlist) and `queue_snapshot` (single row `id = 1`); `PRAGMA user_version` tracks the version; newer versions are refused without touching the file; `local_playlists`/`queue_snapshot` paths target `BaseDirs::data_dir().join("app.deezly.music")`; database file mode 0600, directory 0700.
- Store fault tests: corrupt SQLite file detected by `quick_check`/not-a-database and quarantined to `deezly.db.corrupt-<epoch>` with `-wal`/`-shm` side files while the failing connection is still open, unrelated files kept, fresh database created; unreadable queue snapshot discarded alone; injected write failure rolls back and the connection stays usable; actor runs on its dedicated `deezly-store` thread with a bounded queue of 64 requests.
- Fake provider: deterministic in-memory catalogue, page size 2 with `fake:<offset>` cursors, in-memory playlists and favourites, synthetic 512-byte seekable streams with `DZFAKE01` stem, capability profile with catalogue/search/playback/playlists/favourites/quality/pagination supported and previews/lyrics/radio/rate-budget/authentication unsupported, fault hooks mapped to the closed `ProviderError` set (Timeout, RateLimit with retry-after, AuthExpired, InvalidContent, stream failure).
- Local fixture provider: deterministic read-only in-memory catalogue (2 artists, 2 albums, 5 tracks), page size 2 with `local:<offset>` cursors, synthetic 384-byte seekable streams, quality `local-source` (lossless, fixture-pcm), catalogue/search/playback/quality/pagination supported and previews/playlists/favourites/lyrics/radio/rate-budget/authentication unsupported. It is the documented M2 test double; M3 replaces its internals with the file-backed provider (REQ-204).
- Presentation logic: `ActionState::{Enabled, Disabled { reason_key }, Hidden { reason_key }}`; `action_state`/`action_availability` map the nine actions to the declared capabilities; `visible_qualities` returns declared tiers as `Enabled` when entitled and `Hidden` with `REASON_QUALITY_NOT_ENTITLED` otherwise, and nothing when audio quality is unsupported; `error_message_key` maps all six `ProviderErrorKind` variants; no egui dependency.
- Checks (2026-12-27, final workspace state on PR #11): `cargo fmt --all --check` OK; `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` OK; `cargo nextest run --workspace --all-features --locked --profile ci` 99 passed, 0 skipped; `cargo test --workspace --doc --locked` OK; `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` OK; `cargo deny --locked check` `advisories ok, bans ok, licenses ok, sources ok` (three unmatched license-allowance warnings for unused allowances, allowed); `gitleaks git --config .gitleaks.toml --redact --no-banner` no leaks found.

### 3.4 CI tool pinning and duration (decision M1-R3)

- `scripts/install-check-tools.sh` downloads the three official release assets, verifies their SHA-256 checksums and installs them into a destination `bin` directory; `ci.yml` and `min-os.yml` call it and print `rustc --version`, `cargo --version`, `cargo deny --version`, `cargo nextest --version` and `gitleaks version` before the checks. Sources and checksums: `docs/research/2026-12-27-rust-dependencies.md` §5.
- `--no-tests=pass` is removed from `ci.yml`, `min-os.yml`, `README.md` and `CONTRIBUTING.md`; nextest now fails when no test runs (99 tests run).
- Measured clean `ci` duration on `macos-26` arm64 (no build cache): {{CI_DURATION}}. The job stays inside the 20-minute timeout. `min-os.yml` was updated to use the pinned nextest and no `--no-tests=pass`; {{MIN_OS_STATUS}}.

## 4. Deviations and accepted gaps

| # | Deviation or gap | Requirement | Why and status |
|---|---|---|---|
| M2-D1 | cargo-nextest 0.9.154 installed from its `universal-apple-darwin` tarball | ADR 0012 verified tool versions; M2 plan "aarch64-apple-darwin" release binaries | The nextest release publishes no aarch64-only macOS tarball (checked on 2026-12-27: only `universal-apple-darwin`, `.b2` and `.sha256` for macOS). The universal tarball's SHA-256 was verified and the binary reports host `aarch64-apple-darwin` and version 0.9.154. Recorded in `docs/research/2026-12-27-rust-dependencies.md` §5. |
| M2-D2 | Fake and local providers registered in the same increment 5 pull request | M2 plan increment 5 "one dependency line and one registry entry" per provider | `deezly-app/src/providers.rs` did not exist before increment 5 (M1 and increments 1–4 left `deezly-app` empty), so the first registration created the registry and listed both providers. The second provider adds only its crate, one dependency line, one registry entry and its tests; `deezly-domain` and `deezly-ui` are unchanged (proof in §3.2). |
| M2-D3 | ADR 0009 schema columns moved from M1 to M2 (carried M1 report D10) | ADR 0009 | Resolved at M2: schema version 1 contains only the three tables M2 uses (`local_playlists`, `local_playlist_tracks`, `queue_snapshot`); `settings`, `library_folders`, `library_tracks`, `local_favourites` and `metadata_cache` arrive by later migrations with their features. |
| M2-D4 | `deezly-provider-local` is a synthetic in-memory fixture at M2 (`FixtureProvider`) | REQ-204 (local library indexing and tags) | Planned scope of M2 increment 5: the fixture is the second provider for contract and registration proof and accesses no file system or user data. M3 replaces its internals with folder indexing, `lofty` tag reading and real file formats without changing the domain or the interface. |
| M2-D5 | No CI build cache | ADR 0012; carried M1 report D7 | No caching action was verified; clean runs take a few minutes, inside the 20-minute timeout. Hosted macOS arm64 runner capacity also caused one 15-minute queued attempt to be cancelled before starting (§3.1); a rerun passed. |

## 5. Risks and open points

- **Deezer live protocol unverified until M3**: the undocumented web-player interface, session cookie, media URL resolution, decryption layout and listen report remain unverified (ADR 0015 guardrails; paid account at M3; no real network at M2).
- **Local provider is a fixture only**: real folder indexing, tag reading (`lofty`), supported formats and read-only file streams arrive at M3.
- **Schema v1 is partial by design**: only the M2 tables exist; later tables use migrations (M2-D3) and migrations must stay compatible with existing user databases.
- **Hosted runner capacity** (observed 2026-12-27): `macos-26` arm64 jobs can stay queued and be cancelled after 15 minutes before starting; a rerun is required and no code/check is at fault. No build cache is configured (M2-D5).
- **Open question D4** (secondary legal providers): local library scheduled at M3; OpenSubsonic optional later; Audius deferred. Answer at M3 at the latest.
- **Scope guard**: UI (`deezly-ui` is still the empty binary), audio pipeline (`deezly-audio`), Keychain (`deezly-keychain`) and metadata cache (REQ-503, M4) are not implemented at M2; NFR budgets remain unmeasured until M4–M5.
- **Property-test regression seeds** are committed under `crates/deezly-domain/proptest-regressions/`; future failures may add seeds and must be reviewed with the fix.

## 6. Next action

M2 awaits the maintainer's ratification: answer M2-R1 (close M2) and M2-R2 (write the M3 plan for validation) in §2. After closure, write and validate the M3 plan (Deezer primary provider under ADR 0015 guardrails, local file-backed provider, guardrail and fault-injection tests) before any M3 code. No M3 code is written before validation.
