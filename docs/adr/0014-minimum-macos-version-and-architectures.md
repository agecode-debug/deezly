# ADR 0014 — Minimum macOS Version and Target Architectures

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D3, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC O1, NFR-002; AGENT.md §7.E; ADR 0001, ADR 0004, ADR 0005, ADR 0012, ADR 0013
- Evidence: `docs/research/2026-12-27-platform-distribution-ci.md` §1, §2, §3, §6, `docs/research/2026-12-27-audio-stack.md` §2, `docs/research/2026-12-27-ui-stack-and-macos-integration.md`

## Context and constraints

- Version 1 targets macOS with Apple Silicon first (SPEC §1); minimum version and any Intel support are decided here (NFR-002, AGENT.md §7.E).
- Verified (2026-12-27): latest release macOS 27.3.1 "Golden Gate" (2026-12-21); December 2026 regular security patches cover macOS 27, 26 and 15; macOS 14.8.10 fixed a single CVE and third-party trackers list macOS 14 as out of support (2026-09-14); Apple publishes no end-of-support dates.
- macOS 27 runs only on Apple silicon; macOS 26 Tahoe was the final Intel release (Apple, 2026-09-09).
- Architecture and dependencies: `aarch64-apple-darwin` is a Tier 1 Rust target with host tools (ADR 0001); cpal 0.18.2 requires macOS 14.2+; coreaudio-rs/objc2 crates set lower floors; the minimum macOS of egui/eframe 0.38.1 is not stated by the project (not verified); the Swift HAL API `AudioHardwareSystem` is macOS 15+ and unused by the selected stack.
- Market reference (TelemetryDeck app-telemetry panel, end-Nov 2026, not a census): about 59 % on macOS 26.x, about 30 % on 27.x, roughly 10 % or less on older versions. StatCounter data is unusable in 2026 (research note).
- CI runners: `macos-26` and `macos-15` are arm64; GitHub-hosted runners have no Intel image beyond macOS 26 (`macos-26-intel`, paid minutes like any standard runner, but the target is Apple silicon first).
- Reference machine runs macOS 27.2.1; no macOS 15 machine is on hand.

## Questions

1. What is the minimum supported macOS version?
2. Which CPU architectures are supported in v1?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. macOS 15 (Sequoia) and later, arm64 only** | Deployment target 15.0; single target `aarch64-apple-darwin` | Oldest release still receiving regular security patches; covers every macOS 15/26/27 Mac with Apple silicon; all dependencies satisfy 14.2+; single build and test target; CI `macos-15` validates the floor | Excludes Intel Macs (macOS ≤ 26) and macOS 14 users; not run on macOS 15 hardware before M5 |
| B. macOS 26 and later, arm64 only | Deployment target 26.0 | Matches the majority of the installed base and the CI default image | Drops macOS 15 users while 15 is still patched by Apple; no API in the stack requires 26 |
| C. macOS 15 and later, universal (arm64 + x86_64) | Two slices in one binary | Covers Intel Macs | Double build and test time; no Intel hardware for manual checks; Intel is at its final macOS release; extra binary size (budget); Rosetta-free but short-lived value |
| D. macOS 14 and later, arm64 only | Deployment target 14.0 | Slightly wider reach | macOS 14 is effectively out of regular support; cpal 14.2 floor; tests on an unsupported OS |
| Minimal option: no floor (build for the maintainer's macOS 27 only) | No deployment target set | Zero effort | Accidental use of APIs missing on 15/26; not a platform policy |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Security support and API floor | 25 % | Target at least the oldest OS still getting regular security fixes |
| C2 User reach | 20 % | Share of active Macs able to run the app |
| C3 Testability and CI cost | 20 % | Can CI verify the floor cheaply? |
| C4 Simplicity and maintenance | 15 % | One architecture, few configurations |
| C5 Alignment with dependencies and platform direction | 20 % | cpal ≥ 14.2, Apple silicon direction, Rust Tier 1 target |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D | Minimal |
|---|---|---|---|---|---|
| C1 (25 %) | 5 | 5 | 5 | 3 | 2 |
| C2 (20 %) | 4 | 2 | 5 | 4 | 1 |
| C3 (20 %) | 4 | 4 | 2 | 3 | 5 |
| C4 (15 %) | 5 | 5 | 2 | 5 | 5 |
| C5 (20 %) | 5 | 5 | 4 | 4 | 3 |
| **Weighted total** | **4.60** | **4.20** | **3.75** | **3.70** | **3.05** |

## Decision

Adopt **Option A: macOS 15.0 minimum, arm64 only**.

- Targets: `aarch64-apple-darwin` only, in `rust-toolchain.toml` (ADR 0001) and build scripts. No x86_64 slice, no `universal2`, no conditional code for Intel.
- Deployment target: `MACOSX_DEPLOYMENT_TARGET = "15.0"` in `.cargo/config.toml` (and `LSMinimumSystemVersion = "15.0"` in the bundle, ADR 0013), applied from M1.
- Dependency floor: cpal 0.18.2 needs macOS 14.2 (satisfied); coreaudio-rs 0.14.2 and objc2 crates have no listed minimum (satisfied); egui/eframe minimum is not stated by the project, so M1 verifies the linked binary's `minos` with `otool -l` (must be 15.0 or lower) and the app launches on macOS 15 through CI or a manual check.
- Platform check: `.github/workflows/min-os.yml` (ADR 0012) runs the workspace test suite on GitHub's `macos-15` arm64 image (macOS 15.8.3) on tags and manual dispatch; it is the automated guard for the floor. Launching the GUI on macOS 15 requires a real macOS 15 machine; if none is available at M5, the report states "not verified by launch on macOS 15; validated by deployment target, link check and test run on macOS 15".
- Unsupported: macOS 14 and earlier, Intel Macs, iPad/iOS, Windows, Linux (NFR-002, SPEC N2).
- CI main workflow runs on `macos-26`, the current mainstream OS; a future move to a macOS 27 runner is a workflow edit, not an ADR change.

## Consequences

- Positive: security-supported floor; one architecture keeps builds, tests, package size and manual checklists simple; aligned with Apple's all-silicon direction and with every dependency's floor.
- Negative: no Intel builds; macOS 15 users are covered but not the small tail on macOS 14; 120 Hz and macOS 15 launch checks depend on hardware availability.
- Accepted debt: no macOS 15 machine on hand at G1; the floor is validated through deployment target, link inspection and the `macos-15` CI job.

## Re-examination conditions

- Apple stops regular security patches for macOS 15: raise the floor (for example to 26) in a new ADR.
- egui/eframe or another selected crate raises its minimum above 15: raise the floor or replace the crate.
- Measured demand shows a meaningful Intel audience and the maintainer accepts the test and size cost: add universal builds in a new ADR.
- A required feature needs an API only available after 15.0 (for example a macOS 27-only framework): raise the floor with justification.

## Sources

- `docs/research/2026-12-27-platform-distribution-ci.md` §1 (macOS releases, security coverage, Intel end, market panel), §2 (Xcode and API floors), §3 (runners)
- `docs/research/2026-12-27-audio-stack.md` §2 (cpal macOS 14.2 floor)
- `docs/research/2026-12-27-ui-stack-and-macos-integration.md` §9 (egui minimum not verified)
- `docs/research/2026-12-27-rust-dependencies.md` §1 (`aarch64-apple-darwin` Tier 1)
