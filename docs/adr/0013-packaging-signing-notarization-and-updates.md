# ADR 0013 — Packaging, Signing, Notarization and Updates

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D4, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-205, REQ-306, REQ-603, REQ-605, REQ-701, REQ-706, NFR-012; AGENT.md §7.E, §8.3; ADR 0007, ADR 0009, ADR 0011, ADR 0014, ADR 0015
- Evidence: `docs/research/2026-12-27-platform-distribution-ci.md` §2, §4, §6, `docs/research/2026-12-27-ui-stack-and-macos-integration.md`

## Context and constraints

- macOS app distributed outside the App Store; no administrator privileges at runtime; minimal entitlements (REQ-605, AGENT.md §7.E).
- Repository private until legal advice on the unofficial Deezer provider (`docs/g0/report.md` §4); no public binary release before that.
- Verified (2026-12-27): the reference machine has **no full Xcode** (CommandLineTools only; `xcodebuild` fails) and **no Apple Developer Program membership is known**; free accounts do not get Developer ID certificates or notarization; the program costs $99/year. Developer ID software must be signed with a Developer ID Application certificate, have Hardened Runtime, a secure timestamp, no `get-task-allow`, and be notarized with `xcrun notarytool` then stapled. App Sandbox is optional for Developer ID but required for the Mac App Store. Relevant entitlements: `com.apple.security.app-sandbox`, `com.apple.security.network.client`, `com.apple.security.files.user-selected.read-only`, `com.apple.security.files.bookmarks.app-scope`; a sandboxed app reads its own Keychain items without an extra entitlement. Sparkle 2.11.1 supports sandboxed apps only with additional XPC services and mach-lookup temporary exceptions, and needs a signed release.
- `notify-rust` with `preview-macos-un` (ADR 0004) requires an app bundle.
- Not verified: whether ad-hoc signing with Hardened Runtime and sandbox works on a CommandLineTools-only machine; `xcrun notarytool` availability without full Xcode; whether the maintainer holds an Apple Developer Program membership.

## Questions

1. How is the application packaged?
2. Which entitlements and sandbox rules apply?
3. How is it signed and notarized, today and later?
4. Is there an update mechanism in v1?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Script-built `.app` bundle, ad-hoc signed, sandboxed, no notarization, no updater** | `scripts/bundle.sh` builds release, assembles `Deezly.app`, signs ad-hoc with entitlements; Developer ID + notarization added later under a new ADR when membership exists | Works today with installed tools; minimal entitlements; keeps the release path explicit; no update channel to secure | Other Macs block an ad-hoc build through Gatekeeper until the user overrides (stated limit); no automatic updates |
| B. Developer ID + notarization + Sparkle now | Signed, notarized release with in-app updates | Best trust and update experience | Requires paid membership ($99/year) and full signing tooling not verified here; Sparkle adds XPC services and mach-lookup exceptions to the sandbox; more secrets and process to protect |
| C. Mac App Store | Sandboxed app distributed by Apple | Apple hosting and updates | App Review conflict with the unofficial Deezer provider (REQ-203, ADR 0015); longer review cycles; store commission and rules |
| Minimal option: unsigned `cargo build` binary | No bundle, no signature, no entitlements | Nothing to configure | No notifications (requires bundle), no sandbox, no Finder/Launch Services identity, fails NFR-012 |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Requirement fit (minimal entitlements, no admin, no hidden scripts) | 30 % | REQ-605, NFR-012, §7.E |
| C2 Feasibility today | 25 % | Works with the installed tools and no paid account |
| C3 Security of distribution and updates | 20 % | No unprotected update channel; least privilege |
| C4 User trust and reach | 15 % | Gatekeeper acceptance for other users |
| C5 Maintenance effort | 10 % | Scripts and process to keep working |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (30 %) | 4 | 4 | 3 | 1 |
| C2 (25 %) | 5 | 2 | 1 | 5 |
| C3 (20 %) | 4 | 4 | 4 | 1 |
| C4 (15 %) | 2 | 5 | 4 | 1 |
| C5 (10 %) | 5 | 2 | 2 | 5 |
| **Weighted total** | **4.05** | **3.45** | **2.75** | **2.40** |

## Decision

Adopt **Option A**.

**Bundle layout (created by `scripts/bundle.sh` at M1, used for release at M5)**

```
Deezly.app/
  Contents/
    Info.plist
    MacOS/deezly
    Resources/
      locales/en.ftl, locales/fr.ftl
      AppIcon.icns            (M5)
      LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES.md   (release)
```

- `CFBundleIdentifier`: `app.deezly.music` (working identifier; stays stable across a public rename so Application Support, Keychain service and sandbox container keep their paths).
- `CFBundleName` / `CFBundleDisplayName`: `Deezly` (working name; the neutral public name from G0 decision D3 changes the display name only).
- `CFBundleExecutable`: `deezly`; `CFBundlePackageType`: `APPL`; `CFBundleShortVersionString` / `CFBundleVersion` from the workspace version; `LSMinimumSystemVersion`: `15.0` (ADR 0014); `LSApplicationCategoryType`: `public.app-category.music`; `NSHighResolutionCapable`: true; `NSPrincipalClass`: `NSApplication`; `CFBundleDevelopmentRegion`: `en`.
- Build: `cargo build --release --locked --target aarch64-apple-darwin`; release profile settings (strip, LTO, codegen units) are tuned at M1 within the package-size budget (`docs/verification/nfr-budgets.md`) and recorded in `Cargo.toml`.
- The script is deterministic and contains no network access; it is a development and release tool, never shipped in the bundle.

**Entitlements (`packaging/entitlements.plist`, least privilege)**

| Entitlement | Value | Reason |
|---|---|---|
| `com.apple.security.app-sandbox` | true | Sandbox every build |
| `com.apple.security.network.client` | true | Outbound connections to enabled providers only (REQ-603) |
| `com.apple.security.files.user-selected.read-only` | true | Open panel for local library files and folders (ADR 0004, REQ-204) |
| `com.apple.security.files.bookmarks.app-scope` | true | Persistent access to user-selected library folders across launches (ADR 0009) |

Not requested: `network.server`, `files.user-selected.read-write`, `downloads.read-write`, `apple-events`, `disable-library-validation`, `get-task-allow`, any temporary exception. Keychain access to the app's own items needs no entitlement (ADR 0007).

**Signing today (local, ad-hoc)**

- `codesign --force --sign - --options runtime --entitlements packaging/entitlements.plist Deezly.app` (sign the bundle; do not use `--deep`).
- `codesign --verify --strict` and `codesign -d --entitlements :- Deezly.app` are run by the script and their output archived in `docs/verification/` at M1/M5.
- Not notarized: Gatekeeper on another Mac blocks it ("unidentified developer"); the README and release notes state this limit plainly (AGENT.md §8.3). `com.apple.security.get-task-allow` must never appear in a shipped bundle.
- To verify at M1: ad-hoc signature with `--options runtime` and sandbox entitlements works on the CommandLineTools-only machine and the app launches inside the sandbox; if it does not, the failure is recorded and resolved before M5 (a paid Developer ID is the fallback, see re-examination).

**Release path when a Developer ID exists (future ADR)**

- Obtain an Apple Developer Program membership (maintainer decision; $99/year), create a Developer ID Application certificate, store it in the login Keychain (never in the repository or CI variables without secret protection), sign with a secure timestamp, submit with `xcrun notarytool submit --wait`, staple with `xcrun stapler staple`, verify with `spctl -a -vv`.
- The signing identity, notarization and any updater change are decided in a new ADR that supersedes this one; no release is published before legal advice (Q-C6).

**Updates**

- No updater in v1: no Sparkle, no update check, no network call for updates (REQ-603). Updates are manual: the user downloads a new build and replaces the app; settings, library and Keychain items persist (same bundle identifier and Keychain service).
- The About screen shows the version and build number.
- When signed, notarized releases exist, Sparkle 2.11.1 may be evaluated in a new ADR, including its sandbox XPC services, EdDSA update signing and the temporary mach-lookup exception; it is not added now because an unsigned update channel would be a security weakness.

**Release procedure (M5, documented then in `docs/verification/` or a release doc)**

1. All CI checks green on `main`; tag `vX.Y.Z`.
2. Build with `scripts/bundle.sh`; generate `THIRD-PARTY-NOTICES.md` (ADR 0011) and SHA-256 checksums of the archive.
3. Sign, verify entitlements, archive `codesign` output.
4. Notes in `CHANGELOG.md`; limits stated (ad-hoc, not notarized, macOS 15+ arm64).
5. Publish only if legal advice allows; otherwise keep artifacts private.

## Consequences

- Positive: works today without Xcode or paid account; sandbox and minimal entitlements from the first bundle; explicit, honest signing limits; no update channel to attack.
- Negative: ad-hoc builds are not distributable to ordinary users without Gatekeeper warnings; every new version is a manual download; Developer ID and Sparkle remain future work.
- Accepted debt: bundle script, Info.plist and entitlements are verified at M1; the release path with notarization is specified but not exercised.

## Re-examination conditions

- The maintainer obtains an Apple Developer Program membership or wants public binary distribution: new ADR for Developer ID, notarization (and optionally Sparkle).
- Ad-hoc signing with Hardened Runtime or sandbox fails on the reference machine.
- A required feature needs an entitlement outside the four listed (for example save-panel writes): separate justification and ADR update.
- Legal advice allows a public release: revisit distribution, signing and notices together.

## Sources

- `docs/research/2026-12-27-platform-distribution-ci.md` §2, §4, §6 (Apple notarization, sandbox, Sparkle, tooling gaps)
- `docs/research/2026-12-27-ui-stack-and-macos-integration.md` §6 (notify-rust bundle requirement)
- SPEC REQ-605, NFR-012; AGENT.md §7.E, §8.3
