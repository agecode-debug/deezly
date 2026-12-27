# 2026-12-27 — macOS Platform, Distribution and CI Evidence

- Research date: 2026-12-27
- Question: Which minimum macOS version, architectures, signing/notarization/sandbox rules, CI runners and cost constraints apply to a native Apple Silicon macOS app distributed outside the App Store in late 2026?
- Used for: ADR 0012 (testing and CI), ADR 0013 (packaging, signing, updates), ADR 0014 (platform)
- Method: Apple developer documentation and news, GitHub documentation and runner image readmes, official tool repositories; all accessed 2026-12-27.

## 1. macOS versions and support at the end of 2026

- Latest release: **macOS 27.3.1 "Golden Gate"**, 2026-12-21; concurrent maintenance releases 27.3.1, 26.7.5 (Tahoe), 15.8.5 (Sequoia), 14.8.10 (Sonoma) (Apple security release pages).
- Apple's index page (last indexed update 2026-12-16) lists the latest version as macOS 27.3 and lists Golden Gate 27.3, Tahoe 26.7.4 and Sequoia 15.8.4: https://support.apple.com/en-us/100100
- Regular security patches in December 2026 cover **macOS 27, 26 and 15**. macOS 14's 14.8.10 fixed a single BoringSSL CVE; third-party trackers list macOS 14 as out of support on 2026-09-14. Apple does not publish end-of-support dates.
- **macOS 27 runs only on Apple silicon; macOS 26 Tahoe was the final Intel release** (Apple, 2026-09-09): https://developer.apple.com/news/?id=k1mtkt1k , https://support.apple.com/en-us/127255
- Market share: StatCounter's macOS version breakdown is unusable in 2026 (78.64 % reported as "macOS Catalina" from frozen user-agent versions). TelemetryDeck's app-telemetry panel (end-Nov 2026, not a census): macOS 26.7 37.21 %, 27.2 24.32 %, 26.6 13.95 %, 26.5 8.18 %, 27.0 5.87 % — i.e. about 59 % on 26.x, 30 % on 27.x and roughly 10 % or less on older builds. https://telemetrydeck.com/survey/apple/macOS/versions

## 2. Apple tooling (context)

- Xcode 27.3 (2026-12-14) ships Swift 6.4 and the macOS 27.3 SDK; requires macOS 26.6+ and Apple silicon only. Xcode 26 ships Swift 6.2; Xcode 26.6 is the last 26.x release for Intel hosts. https://developer.apple.com/xcode/system-requirements
- Swift 6.4.2 compiler is installed on the reference machine (CommandLineTools); full Xcode is not installed.
- Key API floors verified in Apple docs: `CommandMenu`/`Commands`, `Settings` macOS 11+; `Window`, `MenuBarExtra` macOS 13+; Observation/SwiftData macOS 14+; `CADisplayLink` macOS 14+; `MediaPlayer` Now Playing macOS 10.12.2+; new `Now Playing` framework macOS 27+; `UNUserNotificationCenter` macOS 10.14+; `NSWorkspace.accessibilityDisplayShouldReduceMotion` macOS 10.12+.

## 3. GitHub Actions runners (2026)

- Standard GitHub-hosted runner labels (GitHub docs):
  - **arm64**: `macos-latest`, `macos-26`, `macos-15`, `xcode-27` — 3-core Apple M1, 7 GB RAM, 14 GB SSD.
  - **Intel**: `macos-26-intel`, `macos-15-intel`.
  - `macos-latest` currently points to **macOS 26 arm64**; `macos-14` retired.
  - https://docs.github.com/en/actions/reference/runners/github-hosted-runners
- Images: `macos-26` (20261123) = macOS 26.7.2, Xcode 26.6 default; `macos-15` (20261215) = macOS 15.8.3, Xcode 16.4 default; `xcode-27` (20261216) = macOS 27.0.1, Xcode 27.1 default (arm64 only, GA 2026-10-16). https://github.com/actions/runner-images , https://github.blog/changelog/2026-10-16-xcode-27-runner-image-generally-available
- Billing: standard runners are free and unlimited only on **public** repositories. Private repositories draw from included compute ($12/month on GitHub Free, $18 on Pro/Team, $300 on Enterprise Cloud); beyond that, standard macOS runners cost **$0.062 per minute** (rounded up per job). Larger macOS runners are Team/Enterprise only and always billed. https://docs.github.com/en/billing/concepts/product-billing/github-actions , https://docs.github.com/en/billing/reference/actions-runner-pricing

## 4. Signing, notarization, sandbox, updates

- **Developer ID + notarization**: sign every executable with a Developer ID Application certificate, enable Hardened Runtime, include a secure timestamp, never ship `com.apple.security.get-task-allow`; upload with `xcrun notarytool` (altool uploads stopped 2023-11-01); staple the ticket to the outermost container (DMG/PKG/ZIP). Notarization is required for Developer ID software built after 2019-06-01 on macOS 10.15+. https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution
- **Paid membership required**: Developer ID certificates and notarization are Apple Developer Program benefits ($99/year); free accounts do not get Mac notarization. https://developer.apple.com/support/compare-memberships
- **App Sandbox**: required for the Mac App Store, optional for Developer ID distribution, but **Hardened Runtime is required for notarization**. https://developer.apple.com/documentation/security/app-sandbox
- Sandbox entitlements relevant to the product:
  - `com.apple.security.app-sandbox` (enable sandbox)
  - `com.apple.security.network.client` (outgoing connections) — https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.network.client
  - `com.apple.security.files.user-selected.read-only` (files chosen by the user via open panel) — https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.files.user-selected.read-only
  - `com.apple.security.files.bookmarks.app-scope` (app-scoped security-scoped bookmarks for persistent access to user-selected folders; available since macOS 10.7.3) — https://developer.apple.com/library/archive/documentation/Miscellaneous/Reference/EntitlementKeyReference/Chapters/EnablingAppSandbox.html , https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox
  - Keychain: a sandboxed app can read/write its own Keychain items without an entitlement; `keychain-access-groups` is only for sharing between apps/helpers. https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps
- **Sparkle** (update framework): 2.11.1 (2026-12-23), MIT plus third-party notices (bsdiff, sais, Ed25519, SUSignatureVerifier); supports macOS 10.13+ and sandboxed apps with extra XPC services and mach-lookup temporary exceptions. https://github.com/sparkle-project/Sparkle/releases/latest , https://sparkle-project.org/documentation/sandboxing/

## 5. Consequences recorded for the ADRs

1. Minimum macOS **15 (Sequoia)** is the oldest release still receiving regular security updates in December 2026; macOS 14 is only receiving isolated fixes. All selected APIs (core Rust stack, cpal 0.18.2 requiring macOS 14.2+) work on 15.
2. Apple silicon only: macOS 27 is Apple silicon only and macOS 26 was the final Intel release; universal builds would add CI and test cost for a platform on its last supported release.
3. CI: `macos-26` (arm64) standard runner. On a private repository, budget $0.062/min after the included amount; keep CI short.
4. Distribution: ad-hoc signed local builds need no Apple account; Developer ID signing and notarization need a paid Apple Developer Program membership ($99/year), not available today.
5. No auto-update in v1 unless a signed release process exists (Sparkle would need signing and sandbox XPC setup).

## 6. Not verified

- A reliable macOS-version user share (StatCounter broken; TelemetryDeck is a non-representative panel).
- Apple end-of-support dates (not published).
- Whether a Developer ID certificate or an Apple Developer Program membership exists for the maintainer (not provided at G1; to ask if distribution is planned).
- The exact minimum macOS supported by egui 0.38.1 / eframe (not stated by the project).
- Compatibility of a CommandLineTools-only build with `codesign --options runtime` and ad-hoc signing for local bundles (to verify at M1 packaging task).
