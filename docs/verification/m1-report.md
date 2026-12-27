# M1 End-of-Milestone Report — Skeleton, CI and Tooling

- Date: 2026-12-27
- Milestone: M1 — Skeleton, CI and tooling (`ROADMAP.md`)
- Status: **Closed — ratified by maintainer decision M1-R1 on 2026-12-27** (AGENT.md §10.2; only the maintainer closes a milestone)
- Repository: <https://github.com/agecode-debug/deezly> (public since 2026-12-27)
- Rule: AGENT.md §10.2 and §11. Evidence files: `docs/verification/m1-bundle-check.md`, `docs/verification/traceability.md`, this report.

## 1. Summary

1. M1 delivers the empty but complete project skeleton: pinned Rust 1.101.0, ten-crate workspace, workspace lints, licence and dependency gates, secret-scan config, open-source files, CI workflows, bundle script and the traceability table.
2. The public name "Deezly" is recorded in ADR 0017 as a dated maintainer decision with the brand and trademark risk accepted; the public repository is open under ADR 0016.
3. CI (`ci`, `pr-title`) passes on PR #1, PR #2 and on `main`; the `dco` check (ADR 0011 sign-off) is required since the close-out pull request.
4. No product feature code, no Deezer network request, no secret, no binary release; `scripts/bundle.sh` produces an empty ad-hoc signed `dist/Deezly.app` with four entitlements and minimum macOS 15.0.
5. All five M1 exit criteria are met. The maintainer ratified and closed M1 on 2026-12-27 and answered decisions M1-R1 to M1-R4 (M1-R2: history rewritten; M1-R3: pin CI tools at M2; M1-R4: GitHub contact only); outcomes are in §2.

## 2. Decisions and outcomes (answered by the maintainer on 2026-12-27)

| # | Decision | Answer | Outcome |
|---|---|---|---|
| M1-R1 | Close M1? | **Yes** (`M1R1 Oui`) | M1 ratified and closed on 2026-12-27 by maintainer decision M1-R1; status set to Closed in `ROADMAP.md`. |
| M1-R2 | M1 commit history (bodies, `REQ-xxx`/ADR references, `Signed-off-by` absent) | **Rewrite if it is the cleanest and correct option** (`M1R2 Si c'est le plus propre et correct oui`) | Chosen and done on 2026-12-27: all 20 commits on `main` rewritten without content changes (commit message and committer identity only) with a body, a `Refs:` line and DCO sign-off; trees unchanged; deviation D6 resolved. At rewrite time the repository had 0 forks, 0 stars and 0 watchers and no issues; branch protection was restored unchanged. Mapping: `STATE.md` session 10; record: `docs/verification/m1-bundle-check.md`. |
| M1-R3 | CI check tools from unpinned Homebrew bottles (deviation D3) | **Yes to the recommended default** (`M1R3 oui`): accept D3 for M1; pin at M2 | D3 accepted for M1. Pinning `cargo-deny` 0.22.3, `cargo-nextest` 0.9.154 and `gitleaks` 8.30.1 is M2 plan increment 6. |
| M1-R4 | Contact channel default (GitHub `@agecode-debug` for conduct; GitHub private vulnerability reporting for security) | **GitHub only** (`M1R4 github seul`) | Kept: GitHub account `@agecode-debug` for conduct and GitHub private vulnerability reporting for security; no e-mail alias. |

## 3. Exit criteria — evidence

M1 was ratified and closed by maintainer decision M1-R1 on 2026-12-27. All criteria were met at closure and remain met after the history rewrite of decision M1-R2.

| # | Criterion (`ROADMAP.md` M1) | Status | Evidence |
|---|---|---|---|
| 1 | All G1 ADRs accepted; `SPEC.md` 0.2.2 or later (now 0.2.3), threat model and budgets protocol validated | Met | ADRs 0001–0017 Accepted (`STATE.md` Gate status; `docs/g1/report.md` §7–§8; ADR 0017 dated maintainer decision of 2026-12-27); SPEC 0.2 validated at G1; 0.2.2 updates REQ-211, O4, N5 and §6 for the name only; 0.2.3 records M1 closure with no requirement change; threat model and `docs/verification/nfr-budgets.md` validated at G1 |
| 2 | Workspace builds on macOS arm64 with the pinned toolchain | Met | `rustc 1.101.0 (4fe83d837 2026-12-22)` selected by `rust-toolchain.toml`; local build and CI log `info: syncing channel updates for 1.101.0-aarch64-apple-darwin`; ten crates listed by `cargo metadata` (`docs/verification/m1-bundle-check.md`) |
| 3 | CI on macOS arm64 passes: format, Clippy denied, tests, docs, licence allowlist, audit, secret scan | Met | Runs [52117571350](https://github.com/agecode-debug/deezly/actions/runs/52117571350) (PR #1), [52117679372](https://github.com/agecode-debug/deezly/actions/runs/52117679372) (`main`, pre-rewrite `d729671`, now `0c7c54d`), [52117863057](https://github.com/agecode-debug/deezly/actions/runs/52117863057) (PR #2), [52118558790](https://github.com/agecode-debug/deezly/actions/runs/52118558790) (`main`, pre-rewrite `6067507`, now `b7da99b`): all `success` on `macos-26` (macOS 26.7.3, arm64). All steps pass: fmt, Clippy `-D warnings`, nextest, doctests, rustdoc `-D warnings`, `cargo deny --locked check`, gitleaks. After the history rewrite of 2026-12-27 (M1-R2), CI run [52125687534](https://github.com/agecode-debug/deezly/actions/runs/52125687534) passes on the rewritten `main` (`a120980`); the runs listed above were executed on the pre-rewrite commits and remain accessible |
| 4 | Licence files and open-source files exist with real channels; changelog updated; README states unofficial status and risks | Met | `LICENSE-MIT`, `LICENSE-APACHE`, `README.md` (notice aligned verbatim with ADR 0017; risks listed), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (contact GitHub `@agecode-debug`), `SECURITY.md` (GitHub private vulnerability reporting, enabled: `{"enabled":true}`), `CHANGELOG.md`; ADR 0016 and ADR 0017 |
| 5 | Pull-request workflow in use; `main` buildable; public repository opened after the files and the public name exist, after a full-history secret scan | Met | PRs [#1](https://github.com/agecode-debug/deezly/pull/1), [#2](https://github.com/agecode-debug/deezly/pull/2) and [#3](https://github.com/agecode-debug/deezly/pull/3) merged by rebase; `main` CI green after each merge; repository public (`visibility: PUBLIC`); gitleaks clean before the first push and on every CI run (including the rewritten history); branch protection on `main`: required checks `ci`, `pr-title`, `dco`; pull request required (0 approvals); linear history; no force push; no deletion; administrators included (restored unchanged after the M1-R2 force push) |

Supporting checks: local fmt, Clippy, nextest (0 tests), doctests, rustdoc, `cargo deny --locked check`, `gitleaks git`, `scripts/bundle.sh`, `codesign --verify --strict`, entitlements dump, `otool -l` minos 15.0, `plutil -lint` — all pass, details in `docs/verification/m1-bundle-check.md`. `min-os` workflow dispatched on `main` (run [52120444631](https://github.com/agecode-debug/deezly/actions/runs/52120444631)) — **success** on the `macos-15` runner (macOS 15.8.3, arm64; Rust 1.101.0 from `rust-toolchain.toml`; `cargo nextest run --workspace --all-features --locked --profile ci --no-tests=pass`: 0 tests).

## 4. Deviations and accepted gaps (dated 2026-12-27)

| # | Deviation or gap | Requirement | Why and status |
|---|---|---|---|
| D1 | Repository created private, then made public after the first pull request merged | ADR 0016 opening conditions; AGENT.md §8.4 | Kept the §8.4 files on `main` at the moment of public opening while still running the first PR through CI. Duration about 25 minutes, no announcement before the public switch; `visibility: PUBLIC` confirmed. Recorded in `m1-bundle-check.md` |
| D2 | Rust installed with `rustup show` instead of `dtolnay/rust-toolchain@1.101.0` | ADR 0012 workflow layout | The `1.101.0` tag does not exist in `dtolnay/rust-toolchain` (checked during M1); `rustup show` reads `rust-toolchain.toml`, the single pinned source; CI log confirms 1.101.0 |
| D3 | CI check tools installed with unpinned `brew install cargo-deny cargo-nextest gitleaks` | ADR 0012 verified versions 0.22.3 / 0.9.154 / 8.30.1; criterion C3 | Homebrew installs current bottles; local versions match the ADR. Drift risk accepted for M1 (decision M1-R3); pinning at M2 is M2 plan increment 6 |
| D4 | `--no-tests=pass` on nextest | ADR 0012 nextest command | Temporary while the skeleton has zero tests; removed at M2 with the first suites |
| D5 | `min-os` workflow is manual/tag only and not a required check | ADR 0012 | By design (cost). Run [52120444631](https://github.com/agecode-debug/deezly/actions/runs/52120444631) succeeded on `macos-15` (macOS 15.8.3, arm64). The macOS 15 floor is supported by the deployment target, `otool -l` minos 15.0 and this job; not verified by launching the app on macOS 15 hardware |
| D6 | M1 commits on `main` (PR #1 and PR #2) had one-line subjects without bodies, `REQ-xxx`/ADR references or `Signed-off-by` | AGENT.md §3.1, §8.4; ADR 0011 DCO | **Resolved on 2026-12-27 by decision M1-R2**: all 20 commits on `main` were rewritten without content changes (commit message and committer identity only) with a body, a `Refs:` line and DCO sign-off (trees unchanged; mapping in `STATE.md` session 10; record in `docs/verification/m1-bundle-check.md`). Conventional Commit title, body, references and `git commit -s` are enforced by the required `dco` check |
| D7 | No build cache in CI | ADR 0012 ("cache enabled at M1 only with a verified caching action") | No caching action was verified at M1; a clean `ci` run takes about 20–40 s, inside the 20-minute timeout; `target/` is not uploaded |
| D8 | Nextest CI profile had `terminate-after = 2` in the first draft | ADR 0012 ("slow-timeout warning only") | Fixed in the close-out pass: `slow-timeout = "60s"` with no termination (nextest configuration reference: default 60 s, no termination) |
| D9 | Issue/PR templates, area labels and milestones M2–M5 were added in the close-out pass, after the public opening | AGENT.md §8.4 ("modèles, étiquettes sobres, jalons alignés sur ROADMAP") | Added before any announcement; repository description and topics set at opening |
| D10 | ADR 0009 places the exact schema-version-1 columns at M1; no store code exists at M1 | ADR 0009 | M1 delivered the skeleton only; the store columns are fixed at M2 with the first store increment (schema version 1 limited to the tables M2 uses; other ADR 0009 tables arrive by migration with their features). Recorded in the M2 plan |

Closure outcomes (2026-12-27, decisions M1-R1 to M1-R4): D3 is accepted for M1 and pinned at M2 (M1-R3); D6 is resolved by the history rewrite (M1-R2); GitHub remains the only contact channel (M1-R4). D1, D2, D5, D7, D8 and D9 stand as recorded; D4 (`--no-tests=pass`) is removed at M2 with the first test suites; D10 records the ADR 0009 schema-column slip from M1 to M2.

Not applicable at M1: manual checklists, accessibility, screenshots and NFR budget measurements (product interface and playback arrive at M4–M5); no severity 1 or 2 anomaly exists (no feature code yet).

## 5. Risks and open questions

- **Brand and trademark** (accepted): "Deezly" is derived from "Deezer"; risk accepted by dated decision (ADR 0017, Q-C3). No trademark search or legal advice was done.
- **Deezer terms and public repository** (accepted): undocumented web-player interface under R4/ADR 0015 (D0); public repository without prior legal advice under ADR 0016 (Q-C6 not obtained); account suspension, endpoint breakage and takedown risk remain.
- **Tool drift** (D3): unpinned CI tool versions; accepted for M1 (decision M1-R3) and pinned in M2 plan increment 6.
- **Minimum macOS 15** (D5): verified by deployment target, link inspection and the `min-os` job, not by a GUI launch on macOS 15 hardware.
- **NFR budgets**: unmeasured targets until M4 (first) and M5 (final); NFB-09 (120 Hz) is not measurable on the reference display.
- **Open question D4**: secondary legal providers (local library in M3; OpenSubsonic optional later; Audius deferred).

## 6. Next action

M1 is closed. The M2 plan (domain core and provider contract in TDD, fake provider and second local/test provider, dependency-rule tests, removal of `--no-tests=pass`, CI tool pinning per M1-R3) is written in `STATE.md` (session 10) and awaits maintainer validation. No M2 code is written before validation.
