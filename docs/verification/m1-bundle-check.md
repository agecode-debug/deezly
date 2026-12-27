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
| Tests | `cargo nextest run --workspace --all-features --locked --profile ci --no-tests=pass` | 0 tests across 10 binaries, 0 passed, exit 0 (skeleton; `--no-tests=pass` is temporary until M2) |
| Doc tests | `cargo test --workspace --doc --locked` | 0 passed, 0 failed, exit 0 |
| Documentation | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | Generated docs for 10 crates, no warnings, exit 0 |
| Dependency policy | `cargo deny --locked check` | `advisories ok, bans ok, licenses ok, sources ok`; warns that some allowed licences are unmatched because there are no external dependencies yet (expected at M1) |
| Secret scan | `gitleaks git --config .gitleaks.toml --redact --no-banner` | Full history scanned, no leaks found |

## Bundle (`scripts/bundle.sh`)

- Output: `dist/Deezly.app` (working name; version 0.1.0 from the workspace manifest), about 448 KiB on disk for the empty skeleton. `dist/` is ignored by git.
- `codesign --verify --strict --verbose=2 dist/Deezly.app`: `valid on disk`, `satisfies its Designated Requirement`.
- `codesign -dv dist/Deezly.app`:
  - `Identifier=app.deezly.music`
  - `Format=app bundle with Mach-O thin (arm64)`
  - `CodeDirectory ... flags=0x10002(adhoc,runtime)`
  - `Signature=adhoc`, `TeamIdentifier=not set`
- Entitlements (`codesign -d --entitlements :-`), exactly the four of ADR 0013: `com.apple.security.app-sandbox`, `com.apple.security.files.bookmarks.app-scope`, `com.apple.security.files.user-selected.read-only`, `com.apple.security.network.client`.
- Minimum OS (`otool -l .../Contents/MacOS/deezly`, `LC_BUILD_VERSION`): `platform 1`, `minos 15.0`, `sdk 27.2` (ADR 0014).
- `Info.plist`: `plutil -lint` OK; `CFBundleIdentifier=app.deezly.music`, `LSMinimumSystemVersion=15.0`, `CFBundleShortVersionString=0.1.0`, `CFBundleExecutable=deezly`.

## CI and public opening

Recorded after the first push to the public repository (see `STATE.md` session 9 for the URL, workflow run and branch-protection settings).

## Not verified at M1

- Launching the bundle as an application: the binary is intentionally empty; the interface arrives at M4.
- `macos-15` runner job (`min-os` workflow): manual dispatch or tags only.
- Keychain, audio output, Deezer protocol: M3–M4 (dated checklists and live checks with the maintainer's paid account).
