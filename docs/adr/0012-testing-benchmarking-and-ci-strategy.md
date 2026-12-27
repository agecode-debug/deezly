# ADR 0012 — Testing, Benchmarking and CI Strategy

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-602, REQ-801, REQ-802, REQ-804, NFR-001, NFR-003, NFR-009; AGENT.md §8.1–§8.3, §10; ADR 0001, ADR 0002, ADR 0006, ADR 0011, ADR 0014
- Evidence: `docs/research/2026-12-27-platform-distribution-ci.md`, `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-prototypes.md`

## Context and constraints

- CI runs on each push and pull request: format, Clippy with warnings denied, tests, documentation build, dependency licence allowlist, vulnerability audit, secret scan (REQ-801).
- Toolchain pinned (REQ-802, ADR 0001: Rust 1.101.0, edition 2024); no `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!` in production code except justified invariants; no `unsafe` without ADR, SAFETY comment and tests.
- Tests: no real network, no real credentials, no real Deezer key (REQ-201, REQ-208); shared provider contract suite (REQ-202); fault injection, property tests, concurrency tests (AGENT.md §8.2); presentation logic tested without launching the UI.
- Verified (2026-12-27): GitHub-hosted `macos-26` and `macos-latest` are arm64 (Apple M1, 3 cores, 7 GB RAM, 14 GB SSD), image macOS 26.7.2 with Xcode 26.6; `macos-15` is arm64 macOS 15.8.3; `macos-14` is retired. On a **private** repository, GitHub Free includes $12/month of compute and standard macOS runners cost **$0.062 per minute** (rounded up per job); public repositories are free. Actions verified: `actions/checkout` v7.0.1, `dtolnay/rust-toolchain` (`@1.101.0`), `actions-rust-lang/setup-rust-toolchain` v2.0.1. Tools: cargo-nextest 0.9.154, cargo-deny 0.22.3, gitleaks 8.30.1, httpmock 0.9.1, wiremock 0.6.5, proptest 1.12.0, insta 1.49.0, criterion 0.8.2, tempfile 3.27.0.
- Repository is private until legal advice (`docs/g0/report.md` §4): CI cost matters. No wall-clock threshold in CI on shared runners; benchmarks only where a decision or budget depends on them, archived in `docs/verification/`.

## Questions

1. Which CI provider, runner and workflow layout?
2. Which test levels, tools and gates?
3. Which lints, and how are they justified?
4. How are benchmarks and the NFR protocol separated from CI?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. GitHub Actions, standard `macos-26` arm64 runner, one required `ci` job** | Single job runs fmt, Clippy, nextest, doctests, docs, cargo-deny and gitleaks sequentially; extra jobs only on tag/manual (minimum-OS check on `macos-15`) | Native arm64 macOS matching the target; one job startup limits per-minute rounding; official images; cheap at expected usage | Shared 3-core runner is slow on clean builds; private-repo minutes cost $0.062/min beyond $12/month included; no caching action version verified yet |
| B. Self-hosted Mac runner | A Mac mini in the maintainer's network | Fast, no per-minute cost, can hold caches | Hardware and maintenance cost; security of a self-hosted runner on a private repo; availability; not available today |
| C. `macos-latest` or `macos-15` as primary | Use the moving label or oldest supported OS | `macos-15` directly checks the minimum OS | `macos-latest` can move without notice; building on 15 does not test the current OS; same runner size |
| Minimal option: local checks only | Scripts run by hand before each commit | Zero CI cost | Fails REQ-801 (checks on push/PR on a macOS arm64 runner); no history of checks for the showcase |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Requirement fit (REQ-801, REQ-802, macOS arm64) | 25 % | Every required check runs on push and PR on arm64 macOS |
| C2 Cost inside the constraint | 20 % | Fits the $12/month included amount at expected usage |
| C3 Reproducibility | 20 % | Pinned image, pinned toolchain, deterministic tests |
| C4 Feedback speed | 15 % | Time from push to result |
| C5 Setup and maintenance | 20 % | No hardware, small configuration |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (25 %) | 5 | 4 | 4 | 1 |
| C2 (20 %) | 4 | 5 | 4 | 5 |
| C3 (20 %) | 5 | 3 | 3 | 2 |
| C4 (15 %) | 3 | 5 | 3 | 3 |
| C5 (20 %) | 5 | 2 | 5 | 5 |
| **Weighted total** | **4.50** | **3.75** | **3.85** | **3.10** |

## Decision

Adopt **Option A**.

**Workflow layout**

- `.github/workflows/ci.yml`: triggered on `push` to `main` and on every `pull_request`; `concurrency: cancel-in-progress` per ref; permissions `contents: read`; `timeout-minutes: 20`.
- One job `ci` on `runs-on: macos-26` (pin the image label, not `macos-latest`); steps in this order, failing fast:
  1. `actions/checkout@v7.0.1` with `fetch-depth: 0` (needed by gitleaks history scan);
  2. Rust toolchain from `rust-toolchain.toml` (1.101.0, rustfmt + clippy) via `dtolnay/rust-toolchain@1.101.0`;
  3. `cargo fmt --all --check`;
  4. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`;
  5. `cargo nextest run --workspace --all-features --locked --profile ci` (profile `ci`: `retries = 0`, `fail-fast = true`, slow-timeout warning only); then `cargo test --workspace --doc --locked`;
  6. `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`;
  7. `cargo deny --locked check` (licences per ADR 0011, bans, advisories, sources);
  8. `gitleaks git --redact --no-banner` (secret scan of full history; config committed at `.gitleaks.toml` with no allowlisted real-looking secrets).
- Cargo build cache: enabled at M1 only with a caching action whose release is verified at that time; if no cache is used, a clean build must stay inside the job timeout (measured in the M1 PR). `target/` is never uploaded as an artifact.
- `.github/workflows/min-os.yml`: manual dispatch (`workflow_dispatch`) and tags `v*`; runs `cargo nextest run --workspace --locked` on `runs-on: macos-15` (arm64, macOS 15.8.3) to check the minimum OS of ADR 0014. Not required on every push (cost).
- Branch protection on `main` (after the M1 PR opens it): required check `ci`, linear history, no direct pushes, pull request required even for the maintainer (AGENT.md §8.3). Branches: `feat/<scope>`, `fix/<scope>`, `docs/<scope>`, `chore/<scope>`. Conventional Commits enforced by PR title check at M1 (script or action verified then).
- Cost target: a typical `ci` run stays under 10 minutes on the 3-core runner (about $0.62 at $0.062/min); with $12 included per month this supports roughly 19 runs per month, so pushes are batched per branch and `cancel-in-progress` avoids duplicate runs. The maintainer may make the repository public later to remove the cost (separate decision).

**Lints and code rules (REQ-802)**

- `[workspace.lints.rust]`: `unsafe_code = "deny"`, `missing_docs = "deny"` (library crates), `unused_must_use = "deny"`, `unreachable_pub = "warn"`, `missing_debug_implementations = "warn"`.
- `[workspace.lints.clippy]`: `all`, `pedantic`, `nursery`, `cargo` = `"warn"` (denied by `-D warnings` in CI); restriction lints `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented` = `"deny"`; `allow_attributes_without_reason = "deny"`.
- `clippy.toml`: `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true` so tests stay concise; production exceptions are per-site `#[expect(..., reason = "...")]` with the invariant explained (for example an index proven by the loop bound).
- Documented allow list for pedantic/nursery noise, each entry justified in `clippy.toml` or the M1 PR: `module_name_repetitions`, `must_use_candidate`, `missing_errors_doc`, `missing_panics_doc`, `cast_precision_loss` (audio sample arithmetic), `cast_possible_truncation` only inside `deezly-audio` with justification, `too_many_lines` for test functions only. Any `#[allow]` in code carries `reason = "..."`.
- `unsafe` is forbidden workspace-wide; the only exception is `deezly-ui/src/macos/` under ADR 0004, each block with `// SAFETY:` and an ADR reference.

**Test levels (AGENT.md §8.2)**

| Level | Scope | Tools |
|---|---|---|
| Unit tests | Domain rules (queue, shuffle, repeat, queue invariants by construction, error mapping, capability presentation logic), parser and mapping functions in providers, store migrations | `cargo test` / nextest, tempfile for store files |
| Property tests | Queue operations (no track lost or duplicated), pagination walk, cache eviction invariants, queue snapshot round-trip | proptest 1.12.0 |
| Contract tests | Shared suite of ADR 0006 for fake, local and Deezer providers (Deezer against httpmock) | `deezly-provider-contract`, httpmock 0.9.1 |
| Fault injection | Timeout, HTTP 429 with `Retry-After`, 401/403 expired session, invalid JSON, invalid content, truncated stream, disk full (small tmpfs-like limit or injected store error), corrupt store files, provider error during resolve | httpmock, injected store/clock traits, tempfile |
| Concurrency tests | Track change and seek cancel in-flight work; stream resolution superseded; queue mutated while resolving; sign-out during playback | tokio paused time (`test-util`), `CancellationToken` |
| Presentation logic | View-model built from capabilities and errors (actions hidden/disabled with reason, quality list, error messages as localisation keys) — no egui launch | unit tests in `deezly-ui` logic modules or `deezly-app` |
| Snapshots | Serialized provider fixtures, queue snapshot JSON, view-model snapshots where structure matters | insta 1.49.0 (reviewed snapshots committed) |
| Manual checklists | Keychain, sign-in, playback, output devices, VoiceOver, 120 Hz, network capture | `docs/verification/`, dated, machine and OS recorded |
| UI tests | Rare; only where a bug cannot be covered by presentation logic | decided case by case, no pixel tests in CI |

- The fake provider is registered in tests and the contract suite runs against it; the local provider runs against generated fixture files (FLAC, MP3, M4A/AAC, M4A/ALAC, Ogg Vorbis, WAV created by test code or tiny committed fixtures with known licences); the Deezer provider runs only against httpmock with synthetic fixtures and synthetic keys.
- A test asserts the dependency rules of ADR 0002 from `cargo metadata` (no provider crate reachable from `deezly-ui`, no UI crate from libraries); a test asserts that user-facing strings are not hard-coded (no string literals in UI rendering paths; keys exist in both `en.ftl` and `fr.ftl`).
- Traceability (AGENT.md §10.1): the traceability table in `docs/verification/traceability.md` is created at M1, maps every REQ and NFR to test identifiers or manual checklists, and is updated at each milestone end.

**Benchmarks**

- criterion 0.8.2 is used only for decisions and budgets that depend on it: decode throughput and first-sound pipeline stages (ADR 0005), store query timings, queue operations on large queues. Benchmarks run locally on the reference machine (not CI), methodology and results archived in `docs/verification/`.
- NFR budgets (startup, memory, CPU, energy, frame time, first sound, package size) are measured with the protocol in `docs/verification/nfr-budgets.md`, at M4 (first measurement) and M5 (final), never in CI.

## Consequences

- Positive: one required job covers every REQ-801 check; arm64 macOS matching the target; secrets and licence gates automated; benchmarks and NFR measurements stay out of noisy shared runners.
- Negative: clean builds on 3 cores may be slow; private-repo minutes are finite; no coverage threshold in CI (coverage is an indicator only).
- Accepted debt: the caching action and PR-title check tool are pinned at M1 after verification; the M1 PR measures job duration and adjusts the cost statement.

## Re-examination conditions

- `ci` routinely exceeds the cost target or the 20-minute timeout on `macos-26`.
- GitHub changes runner labels, images or billing; or the repository becomes public (revisit cost and visibility).
- A test proves flaky on the shared runner: fix or quarantine with an issue; never add retries to hide it.
- The dependency-rule or localisation static tests cannot be expressed reliably from `cargo metadata` or source inspection.
- The project needs a check that cannot run on GitHub-hosted runners.

## Sources

- `docs/research/2026-12-27-platform-distribution-ci.md` §3 (runners, images, billing)
- `docs/research/2026-12-27-rust-dependencies.md` §3 (tool versions and licences), §1 (toolchain)
- `docs/research/2026-12-27-prototypes.md` (toolchain build check on the reference machine)
- SPEC REQ-801, REQ-802, REQ-804; AGENT.md §8.1–§8.3, §10
