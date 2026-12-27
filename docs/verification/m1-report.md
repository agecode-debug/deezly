# M1 End-of-Milestone Report — Skeleton, CI and Tooling

- Date: 2026-12-27
- Milestone: M1 — Skeleton, CI and tooling (`ROADMAP.md`)
- Status: **Ready to close — to ratify** (AGENT.md §10.2; only the maintainer closes a milestone)
- Repository: <https://github.com/agecode-debug/deezly> (public since 2026-12-27)
- Rule: AGENT.md §10.2 and §11. Evidence files: `docs/verification/m1-bundle-check.md`, `docs/verification/traceability.md`, this report.

## 1. Summary

1. M1 delivers the empty but complete project skeleton: pinned Rust 1.101.0, ten-crate workspace, workspace lints, licence and dependency gates, secret-scan config, open-source files, CI workflows, bundle script and the traceability table.
2. The public name "Deezly" is recorded in ADR 0017 as a dated maintainer decision with the brand and trademark risk accepted; the public repository is open under ADR 0016.
3. CI (`ci`, `pr-title`) passes on PR #1, PR #2 and on `main`; the new `dco` check (ADR 0011 sign-off) becomes required with this close-out pull request.
4. No product feature code, no Deezer network request, no secret, no binary release; `scripts/bundle.sh` produces an empty ad-hoc signed `dist/Deezly.app` with four entitlements and minimum macOS 15.0.
5. All five M1 exit criteria are met; three decisions are requested below: ratification, treatment of the M1 commit history, and CI tool pinning.

## 2. Decisions requested

| # | Decision | Default recommended | Alternative |
|---|---|---|---|
| M1-R1 | Close M1? | Ratify and close M1; next step is the M2 plan | Request changes (listed in §4–§5) before closing |
| M1-R2 | M1 commit history: commits on `main` have one-line subjects without bodies, `REQ-xxx`/ADR references or `Signed-off-by` (AGENTS.md §3.1, §8.4; ADR 0011) | Keep the history as recorded deviation D6; commit bodies, requirement/ADR references and DCO sign-off are enforced from the close-out PR onward | Rewrite `main` (requires temporarily lifting the administrator-enforced protection); repo is hours old with no forks |
| M1-R3 | CI check tools are installed from unpinned Homebrew bottles (deviation D3) | Pin versions at M2 with a verified installer action or prebuilt binaries; accept for M1 | Pin now with `cargo install --version` (slower CI) |
| M1-R4 | Contact channel default (GitHub `@agecode-debug` for conduct; GitHub private vulnerability reporting for security) | Keep GitHub only | Provide a dedicated e-mail alias and replace the two references |

## 3. Exit criteria — evidence

| # | Criterion (`ROADMAP.md` M1) | Status | Evidence |
|---|---|---|---|
| 1 | All G1 ADRs accepted; `SPEC.md` 0.2.2, threat model and budgets protocol validated | Met | ADRs 0001–0017 Accepted (`STATE.md` Gate status; `docs/g1/report.md` §7–§8; ADR 0017 dated maintainer decision of 2026-12-27); SPEC 0.2 validée at G1, 0.2.2 updates REQ-211, O4, N5 and §6 for the name only; threat model and `docs/verification/nfr-budgets.md` validated at G1 |
| 2 | Workspace builds on macOS arm64 with the pinned toolchain | Met | `rustc 1.101.0 (4fe83d837 2026-12-22)` selected by `rust-toolchain.toml`; local build and CI log `info: syncing channel updates for 1.101.0-aarch64-apple-darwin`; ten crates listed by `cargo metadata` (`docs/verification/m1-bundle-check.md`) |
| 3 | CI on macOS arm64 passes: format, Clippy denied, tests, docs, licence allowlist, audit, secret scan | Met | Runs [52117571350](https://github.com/agecode-debug/deezly/actions/runs/52117571350) (PR #1), [52117679372](https://github.com/agecode-debug/deezly/actions/runs/52117679372) (`main` `d729671`), [52117863057](https://github.com/agecode-debug/deezly/actions/runs/52117863057) (PR #2), [52118558790](https://github.com/agecode-debug/deezly/actions/runs/52118558790) (`main` `6067507`): all `success` on `macos-26` (macOS 26.7.3, arm64). All steps pass: fmt, Clippy `-D warnings`, nextest, doctests, rustdoc `-D warnings`, `cargo deny --locked check`, gitleaks |
| 4 | Licence files and open-source files exist with real channels; changelog updated; README states unofficial status and risks | Met | `LICENSE-MIT`, `LICENSE-APACHE`, `README.md` (notice aligned verbatim with ADR 0017; risks listed), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (contact GitHub `@agecode-debug`), `SECURITY.md` (GitHub private vulnerability reporting, enabled: `{"enabled":true}`), `CHANGELOG.md`; ADR 0016 and ADR 0017 |
| 5 | Pull-request workflow in use; `main` buildable; public repository opened after the files and the public name exist, after a full-history secret scan | Met | PRs [#1](https://github.com/agecode-debug/deezly/pull/1) and [#2](https://github.com/agecode-debug/deezly/pull/2) merged by rebase; `main` CI green after each merge; repository public (`visibility: PUBLIC`); gitleaks clean before the first push and on every CI run; branch protection on `main`: required checks `ci`, `pr-title`, `dco`; pull request required (0 approvals); linear history; no force push; no deletion; administrators included |

Supporting checks: local fmt, Clippy, nextest (0 tests), doctests, rustdoc, `cargo deny --locked check`, `gitleaks git`, `scripts/bundle.sh`, `codesign --verify --strict`, entitlements dump, `otool -l` minos 15.0, `plutil -lint` — all pass, details in `docs/verification/m1-bundle-check.md`. `min-os` workflow dispatched on `main` (run [52120444631](https://github.com/agecode-debug/deezly/actions/runs/52120444631)) — **success** on the `macos-15` runner (macOS 15.8.3, arm64; Rust 1.101.0 from `rust-toolchain.toml`; `cargo nextest run --workspace --all-features --locked --profile ci --no-tests=pass`: 0 tests).

## 4. Deviations and accepted gaps (dated 2026-12-27)

| # | Deviation or gap | Requirement | Why and status |
|---|---|---|---|
| D1 | Repository created private, then made public after the first pull request merged | ADR 0016 opening conditions; AGENT.md §8.4 | Kept the §8.4 files on `main` at the moment of public opening while still running the first PR through CI. Duration about 25 minutes, no announcement before the public switch; `visibility: PUBLIC` confirmed. Recorded in `m1-bundle-check.md` |
| D2 | Rust installed with `rustup show` instead of `dtolnay/rust-toolchain@1.101.0` | ADR 0012 workflow layout | The `1.101.0` tag does not exist in `dtolnay/rust-toolchain` (checked during M1); `rustup show` reads `rust-toolchain.toml`, the single pinned source; CI log confirms 1.101.0 |
| D3 | CI check tools installed with unpinned `brew install cargo-deny cargo-nextest gitleaks` | ADR 0012 verified versions 0.22.3 / 0.9.154 / 8.30.1; criterion C3 | Homebrew installs current bottles; local versions match the ADR. Drift risk accepted for M1; decision M1-R3 proposes pinning at M2 |
| D4 | `--no-tests=pass` on nextest | ADR 0012 nextest command | Temporary while the skeleton has zero tests; removed at M2 with the first suites |
| D5 | `min-os` workflow is manual/tag only and not a required check | ADR 0012 | By design (cost). Run [52120444631](https://github.com/agecode-debug/deezly/actions/runs/52120444631) succeeded on `macos-15` (macOS 15.8.3, arm64). The macOS 15 floor is supported by the deployment target, `otool -l` minos 15.0 and this job; not verified by launching the app on macOS 15 hardware |
| D6 | M1 commits on `main` (PR #1 and PR #2) have one-line subjects without bodies, `REQ-xxx`/ADR references or `Signed-off-by` | AGENT.md §3.1, §8.4; ADR 0011 DCO | Written before the close-out pass; not rewritten because `main` is protected with administrator enforcement and the history is public. From the close-out PR onward: Conventional Commit title, body saying why, requirement/ADR reference when one exists, `git commit -s`; enforced by the required `dco` check. Decision M1-R2 |
| D7 | No build cache in CI | ADR 0012 ("cache enabled at M1 only with a verified caching action") | No caching action was verified at M1; a clean `ci` run takes about 20–40 s, inside the 20-minute timeout; `target/` is not uploaded |
| D8 | Nextest CI profile had `terminate-after = 2` in the first draft | ADR 0012 ("slow-timeout warning only") | Fixed in the close-out pass: `slow-timeout = "60s"` with no termination (nextest configuration reference: default 60 s, no termination) |
| D9 | Issue/PR templates, area labels and milestones M2–M5 were added in the close-out pass, after the public opening | AGENT.md §8.4 ("modèles, étiquettes sobres, jalons alignés sur ROADMAP") | Added before any announcement; repository description and topics set at opening |

Not applicable at M1: manual checklists, accessibility, screenshots and NFR budget measurements (product interface and playback arrive at M4–M5); no severity 1 or 2 anomaly exists (no feature code yet).

## 5. Risks and open questions

- **Brand and trademark** (accepted): "Deezly" is derived from "Deezer"; risk accepted by dated decision (ADR 0017, Q-C3). No trademark search or legal advice was done.
- **Deezer terms and public repository** (accepted): undocumented web-player interface under R4/ADR 0015 (D0); public repository without prior legal advice under ADR 0016 (Q-C6 not obtained); account suspension, endpoint breakage and takedown risk remain.
- **Tool drift** (D3): unpinned CI tool versions; decision M1-R3.
- **Minimum macOS 15** (D5): verified by deployment target, link inspection and the `min-os` job, not by a GUI launch on macOS 15 hardware.
- **NFR budgets**: unmeasured targets until M4 (first) and M5 (final); NFB-09 (120 Hz) is not measurable on the reference display.
- **Open question D4**: secondary legal providers (local library in M3; OpenSubsonic optional later; Audius deferred).

## 6. Next action

The maintainer answers M1-R1 to M1-R4. If M1 is ratified, the agent writes the M2 plan in `STATE.md` (domain core and provider contract in TDD, fake provider and second local/test provider, dependency-rule tests, removal of `--no-tests=pass`, CI tool pinning per M1-R3) and submits it for validation before execution.
