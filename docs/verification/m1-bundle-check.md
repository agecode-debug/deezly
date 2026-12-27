# M1 Verification Record — Skeleton, Bundle and Local Checks

- Date: 2026-12-27
- Milestone: M1 (skeleton, CI and tooling)
- Machine: Mac17,3 (Apple M5), 24 GB, macOS 27.2.1 (26B131), arm64 — reference machine (`docs/verification/nfr-budgets.md` §1)
- Rule: R6, AGENT.md §10.2. Commands were run after the last code change; outputs below are copied from the session logs (trimmed to the relevant lines).

## Tool versions

- `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0 (6b5fa4792 2026-12-16)` — selected by `rust-toolchain.toml`.
- `cargo-deny 0.22.3`, `cargo-nextest 0.9.154`, `gitleaks 8.30.1` (Homebrew bottles on the reference machine).

## Local checks

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all --check` | OK (exit 0) |
| Clippy | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Finished, exit 0 (lints of ADR 0012 active; one `#[allow(clippy::missing_const_for_fn, reason = ...)]` on the empty `main`) |
| Tests | `cargo nextest run --workspace --all-features --locked --profile ci --no-tests=pass` | 0 tests across 10 binaries, 0 passed, exit 0 (skeleton; `--no-tests=pass` is temporary until M2). CI profile: `retries = 0`, `fail-fast = true`, `slow-timeout = "60s"` with no termination (warning only, per ADR 0012 and the nextest configuration reference) |
| Doc tests | `cargo test --workspace --doc --locked` | 0 passed, 0 failed, exit 0 |
| Documentation | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | Generated docs for 10 crates, no warnings, exit 0 |
| Dependency policy | `cargo deny --locked check` | `advisories ok, bans ok, licenses ok, sources ok`; warns that some allowed licences are unmatched because there are no external dependencies yet (expected at M1) |
| Secret scan | `gitleaks git --config .gitleaks.toml --redact --no-banner` | Full history scanned, no leaks found |

## Bundle (`scripts/bundle.sh`)

- Output: `dist/Deezly.app` (version 0.1.0 from the workspace manifest), about 448 KiB on disk for the empty skeleton. `dist/` is ignored by git.
- `codesign --verify --strict --verbose=2 dist/Deezly.app`: `valid on disk`, `satisfies its Designated Requirement`.
- `codesign -dv dist/Deezly.app`:
  - `Identifier=app.deezly.music`
  - `Format=app bundle with Mach-O thin (arm64)`
  - `CodeDirectory ... flags=0x10002(adhoc,runtime)`
  - `Signature=adhoc`, `TeamIdentifier=not set`
- Entitlements (`codesign -d --entitlements :-`), exactly the four of ADR 0013: `com.apple.security.app-sandbox`, `com.apple.security.files.bookmarks.app-scope`, `com.apple.security.files.user-selected.read-only`, `com.apple.security.network.client`.
- Minimum OS (`otool -l .../Contents/MacOS/deezly`, `LC_BUILD_VERSION`): `platform 1`, `minos 15.0`, `sdk 27.2` (ADR 0014).
- `Info.plist`: `plutil -lint` OK; `CFBundleIdentifier=app.deezly.music`, `LSMinimumSystemVersion=15.0`, `CFBundleShortVersionString=0.1.0`, `CFBundleExecutable=deezly`.

## CI and public opening (2026-12-27)

- Repository: <https://github.com/agecode-debug/deezly> (public). It was created private on 2026-12-27 so that the pull request could run CI while the open-source files were not yet on `main`; it was made public right after the merge, before any announcement. `gh repo view` confirms `visibility: PUBLIC`.
- Pull request: [#1](https://github.com/agecode-debug/deezly/pull/1) "chore(m1): add workspace skeleton, CI and open-source files" — checks `ci` (pass, 20 s) and `pr-title` (pass, 3 s); merged by rebase into `main` (`0c7c54d`, seven commits on top of `23cabda`; hashes after the history rewrite below); branch deleted.
- CI run on PR #1: <https://github.com/agecode-debug/deezly/actions/runs/52117571350> — success on the `macos-26` runner (macOS 26.7.3, arm64; Rust 1.101.0-aarch64-apple-darwin installed from `rust-toolchain.toml`). All steps pass: format, Clippy `-D warnings`, nextest (0 tests), doctests, rustdoc `-D warnings`, `cargo deny --locked check` (`advisories ok, bans ok, licenses ok, sources ok`), gitleaks (`no leaks found`).
- CI run on `main` after PR #1: <https://github.com/agecode-debug/deezly/actions/runs/52117679372> — success.
- Pull request [#2](https://github.com/agecode-debug/deezly/pull/2) "docs(m1): record public opening and CI verification" — checks pass (run <https://github.com/agecode-debug/deezly/actions/runs/52117863057>); merged by rebase (`main` at `b7da99b`, pre-rewrite `6067507`). CI run on `main` at `b7da99b` (pre-rewrite `6067507`): <https://github.com/agecode-debug/deezly/actions/runs/52118558790> — success.
- Branch protection on `main` (classic protection): required status checks `ci`, `pr-title` and `dco` (the `dco` check was added in the close-out pass); pull request required (0 required approvals, so the maintainer can merge their own pull request); linear history required; force pushes and deletions blocked; rules enforced for administrators.
- The `min-os` workflow was dispatched on `main` (2026-12-27): run <https://github.com/agecode-debug/deezly/actions/runs/52120444631> — success on `macos-15` (macOS 15.8.3, arm64; Rust 1.101.0 from `rust-toolchain.toml`; nextest 0 tests).
- End-of-milestone report with all exit criteria, deviations and open decisions: `docs/verification/m1-report.md`.
- GitHub private vulnerability reporting enabled (`GET /repos/agecode-debug/deezly/private-vulnerability-reporting` returns `{"enabled":true}`).
- Repository metadata: description "Unofficial native macOS Deezer client in Rust (early development)"; topics `rust`, `macos`, `deezer`, `music`, `desktop-app`.
- Not required: the `min-os` workflow stays manual dispatch or tags only.

## History rewrite (2026-12-27, decision M1-R2)

- Decision: the maintainer chose the rewrite if it is the cleanest and correct fix (M1-R2, `m1-report.md` §2). At rewrite time the repository had 0 forks, 0 stars and 0 watchers and no issues; it was created on 2026-12-27 at 13:44 UTC.
- What changed: all 20 commits of `main` were rewritten without content changes (commit message and committer identity only) — body explaining why, `Refs:` line with REQ/ADR references, `Signed-off-by`, committer identity `Sacha <99119244+agecode-debug@users.noreply.github.com>`. Trees, author dates and committer dates are unchanged (`git diff` between the pre-rewrite and rewritten tips is empty).
- Protection: removed only for the force push, then restored unchanged (required checks `ci`, `pr-title`, `dco`; pull request required with 0 approvals; linear history; no force push; no deletions; administrators enforced).
- Checks: full-history `gitleaks git` passes on the rewritten history; a DCO-style loop verifies a body, `Refs:` and `Signed-off-by` on all 20 commits; CI run [52125687534](https://github.com/agecode-debug/deezly/actions/runs/52125687534) passes on the rewritten `main` (`a120980`). Runs listed above were executed on the pre-rewrite commits and remain accessible; old commits also stay reachable through PRs #1–#3.
- Mapping (pre-rewrite → rewritten, short hashes; full table in `STATE.md` session 10): `1cdad1a`→`0fc25b8`, `d83d752`→`709ca10`, `06a95f3`→`c221718`, `abde96e`→`dfbfb09`, `0ae4f6f`→`4029784`, `dfb1a5e`→`23cabda`, `8ff7d45`→`fb9ebad`, `f811fa2`→`ffb4328`, `e5a78c8`→`5740c75`, `b7a02ed`→`6ed7766`, `b2c19be`→`f226ea3`, `57ac985`→`77b4613`, `d729671`→`0c7c54d`, `6067507`→`b7da99b`, `9c86af7`→`81bb5a7`, `9387c33`→`2f6214b`, `25b7610`→`2b09d62`, `1f3d3c2`→`c823231`, `59efcd4`→`c3d454f`, `87e674b`→`a120980`.

## Not verified at M1

- Launching the bundle as an application: the binary is intentionally empty; the interface arrives at M4.
- A GUI launch on real macOS 15 hardware: the floor is covered by the deployment target, `otool -l` minos 15.0 and the `min-os` runner job, not by launching the app on macOS 15 (D5).
- Keychain, audio output, Deezer protocol: M3–M4 (dated checklists and live checks with the maintainer's paid account).
