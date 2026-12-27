# 2026-12-27 — UI Stack and macOS Integration Evidence

- Research date: 2026-12-27
- Question: Which UI technology can meet the macOS requirements (VoiceOver, full keyboard navigation, native menus, Now Playing, notifications, 120 Hz, localization) for a Rust-core music client, and what are the verified limits of each family?
- Used for: ADR 0004 (interface stack), ADR 0014 (platform), `docs/security/threat-model.md`
- Method: web research on primary sources (project repositories, changelogs, docs.rs, crates.io API, Apple developer documentation) on 2026-12-27; local environment inspection on the reference machine.

## 1. Reference machine facts (verified locally on 2026-12-27)

- Hardware: `Mac17,3`, Apple M5, 24 GB RAM, built-in Liquid Retina display 2560 × 1664 (10-core GPU, Metal 4 support). `system_profiler` reports no refresh rate; no ProMotion 120 Hz display is attached.
- OS: macOS 27.2.1 (build 26B131), arm64.
- Toolchains: rustc/cargo 1.99.1 (rustup 1.29.3, toolchains `stable` and `1.98.1`); git 2.54.0; Swift 6.4.2 compiler present.
- **No full Xcode**: `xcodebuild` fails with "requires Xcode, but active developer directory '/Library/Developer/CommandLineTools' is a command line tools instance".

## 2. egui / eframe 0.38.1 (2026-12-15)

- License MIT OR Apache-2.0; crate `rust-version` 1.95 (crates.io API, 2026-12-27).
- eframe 0.38.1 features (crates.io API): `default = accesskit + clipboard + default_fonts + links + system_fonts + wayland + web_screen_reader + wgpu + winit/default + x11`; `wgpu` is a supported backend (eframe 0.38.1 depends on wgpu ^30.0), `system_fonts` enables `egui_system_font_provider`.
- API stability: README says "interfaces are still in flux. New releases will have breaking changes" and "If you want something that doesn't break when you upgrade it, egui isn't for you (yet)."
- Accessibility: README and `docs/accessibility.md` state that AccessKit implements native accessibility APIs on Windows and macOS; eframe enables it by default on native platforms with an adapter. 0.38.0 improved coverage (panel resize handles, `accesskit::Role`, accessible names, hidden invisible widgets, arrow-key navigation in menus).
- Known accessibility gaps (open in late 2026):
  - `egui::MenuBar` entries are exposed as buttons, not as a menu bar with menu items (issue #9084, 2026-12-09).
  - eframe initializes AccessKit only for the root viewport; secondary/immediate viewports expose no accessibility tree (issue #9342, 2026-12-21).
  - AccessKit's macOS adapter README and open issues: list-box selected state not reported; open VoiceOver issues on expanded state (#904), `AXVisibleCharacterRange` (#906), `AXDescription` (#901), `AXLanguage` (#902), menu-item checked state (#928), dropped polite announcements (#852) (AccessKit repo, Dec 2026).
- Keyboard navigation: Tab/Shift+Tab focus for clickable widgets exists since egui 0.11 (Space/Enter activates, arrows adjust sliders/DragValue); `TextEdit` lets Tab move focus by default.
- Native macOS menu bar: no built-in NSMenu application menu; egui has only its in-window menu bar. Native system menu bar is an open feature request (#3411, 2023; discussion #3293). The practical route is `muda` with winit/eframe glue (DIY integration).
- Text input: "Much improved IME" PR #7967 merged 2026-03-24 (shipped in 0.35.0, 2026-06-25), tested on macOS 15.7.3 with Chinese, Japanese and Korean IMEs. **Dead keys on macOS remain an open bug** (#4439, opened 2024-05-01).
- 120 Hz: `ViewportInfo::monitor_refresh_rate` added in 0.38.0 (#8950); present mode/frame latency set through `WgpuConfiguration`/`SurfaceConfig`; no built-in 120 Hz/ProMotion scheduler (open request #9292, 2026-12-11).
- Not found: an explicit minimum macOS version for egui/eframe 0.38.1; any ProMotion-specific mode.

## 3. iced 0.14.0 (2025-12-07)

- MIT; MSRV 1.88; newest release on crates.io as of 2026-12-27; 0.15 in development.
- Accessibility: not integrated in 0.14.0. "Implement accessibility support" #552 open since 2020-10-05; PR #3281 "Accessibility support" closed unmerged 2026-03-14; draft PR #3111 (AccessKit, Button/Text only) open; PR #3577 (2026-12-11) documents current accessibility support.
- No built-in native application menu (feature request #2292).

## 4. GPUI 0.3.0 (2026-12-09)

- Apache-2.0; pre-1.0, "releases can include breaking API changes"; docs at gpui.rs (Sep 2026).
- Accessibility: AccessKit-backed, documented roles/names/state/actions (gpui.rs accessibility docs).
- macOS requirements: Metal rendering; requires full Xcode and macOS components (`xcrun --sdk macosx metal`, `metallib`), `xcode-select` to full Xcode (gpui.rs macOS platform docs). No stated minimum macOS version found (shader build target macOS 12.0 only).

## 5. Native Apple UI with a Rust core (SwiftUI / AppKit + UniFFI)

- UniFFI 0.33.0 (2026-11-25; MPL-2.0): Swift binding generation documented as "production-quality"; Rust errors become Swift `Error` enums; async Rust functions supported (Tokio opt-in); async callback interfaces/foreign traits supported; "partial support for Swift 6" — most generated code is `Sendable`, async code does not conform (issue #2448). Requires `uniffi-bindgen`/`uniffi-bindgen-swift`, generated C header/modulemap/Swift file and an Xcode build rule linking the Rust static library/framework.
- swift-bridge 0.1.59 (2026-01-06; MIT OR Apache-2.0): low activity (no release in ~12 months), Swift 6.0+ required, several type gaps (`&[T]`, closures not implemented).
- SwiftUI APIs verified in Apple documentation: `Commands`/`CommandMenu` macOS 11+; `Settings` scene macOS 11+; `AccessibilityFocusState` macOS 12+; `accessibilityReduceMotion` environment macOS 10.15+; `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter` macOS 10.12.2+; new `Now Playing` framework macOS 27+ (Apple warns not to mix it with MediaPlayer's APIs for local playback); `UNUserNotificationCenter` macOS 10.14+; String Catalogs recommended from Xcode 15+ and adoptable without raising the deployment target; `CADisplayLink` on macOS 14+, `NSScreen.maximumFramesPerSecond`/`minimumRefreshInterval` macOS 12+; no SwiftUI-specific preferred-frame-rate API found.
- Tooling consequence: a SwiftUI shell requires full Xcode (absent on the reference machine) and a two-language build (Rust static library + generated bindings + Swift target).

## 6. Rust wrapper crates for native macOS integration

| Crate | Latest (date) | License | Role on macOS | Verified limits |
|---|---|---|---|---|
| muda | 0.22.3 (2026-12-17) | Apache-2.0 OR MIT | Native NSMenu application menu via `Menu::init_for_nsapp()`; accelerators | Main-thread only (most calls panic otherwise); root accepts only `Submenu`; predefined Cut/Copy/Paste rely on the Cocoa responder chain, which non-native views may not implement |
| souvlaki | 0.9.3 (2026-10-27) | MIT | Now Playing info (`MPNowPlayingInfoCenter`) and media keys (`MPRemoteCommandCenter`) | Low activity; 1.0 rewrite unmerged/unstable; needs an AppDelegate/winit event loop; missing newer commands (like) pending PR #87 |
| notify-rust | 4.19.1 (2026-12-20) | MIT OR Apache-2.0 | Desktop notifications | Default macOS backend uses Apple-deprecated `NSUserNotificationCenter`; `preview-macos-un` feature uses `UNUserNotificationCenter` and requires an app bundle |
| objc2-user-notifications | 0.3.2 (2025-10-04) | Zlib OR Apache-2.0 OR MIT | Raw `UNUserNotificationCenter` bindings | Raw API; delegate/authorization/bundle handled by the app; within the active objc2 monorepo |
| objc2-media-player | 0.3.2 (2025-10-04) | Zlib OR Apache-2.0 OR MIT | Raw MediaPlayer bindings | Raw API; would need `unsafe` in our code |

## 7. Other verified Apple facts used by the UI decision

- `NSWorkspace.accessibilityDisplayShouldReduceMotion` (macOS 10.12+) and notification `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` (Apple developer docs).
- AppKit Swift HAL API `AudioHardwareSystem` and friends are macOS 15+ (see audio note); not required by the chosen stack.

## 8. Sources (all accessed 2026-12-27)

- egui releases/README/CHANGELOG/accessibility docs: https://github.com/emilk/egui/releases/tag/0.38.1 , https://github.com/emilk/egui/blob/main/README.md , https://github.com/emilk/egui/blob/main/docs/accessibility.md , https://github.com/emilk/egui/blob/main/CHANGELOG.md
- egui issues: #9084, #9342, #3411, #4439, #9292 (https://github.com/emilk/egui/issues/NNNN); PR #7967 (https://github.com/emilk/egui/pull/7967)
- AccessKit macOS adapter README and issues: https://github.com/AccessKit/accesskit/blob/main/adapters/macos/README.md (issues #852, #901, #902, #904, #906, #928)
- eframe feature list: https://crates.io/api/v1/crates/eframe/0.38.1 (features) and dependencies API
- iced: https://github.com/iced-rs/iced/releases/tag/0.14.0 , https://github.com/iced-rs/iced/issues/552 , /pull/3281 , /pull/3111 , /pull/3577 , /issues/2292
- GPUI: https://crates.io/crates/gpui , https://gpui.rs/docs/ , https://gpui.rs/docs/platforms/macos , https://gpui.rs/docs/app/accessibility
- UniFFI: https://github.com/mozilla/uniffi-rs/tags , https://crates.io/crates/uniffi/0.33.0 , https://mozilla.github.io/uniffi-rs/latest/swift/overview.html , https://mozilla.github.io/uniffi-rs/latest/swift/uniffi-bindgen-swift.html , https://mozilla.github.io/uniffi-rs/swift/xcode.html
- swift-bridge: https://github.com/chinedufn/swift-bridge/releases , https://github.com/chinedufn/swift-bridge/blob/master/README.md
- SwiftUI / Apple: https://developer.apple.com/documentation/swiftui/settings , .../swiftui/commands , .../swiftui/accessibilityfocusstate , .../swiftui/environmentvalues/accessibilityreducemotion , https://developer.apple.com/documentation/mediaplayer/mpnowplayinginfocenter , https://developer.apple.com/documentation/nowplaying , https://developer.apple.com/documentation/usernotifications/unusernotificationcenter , https://developer.apple.com/documentation/xcode/localizing-and-varying-text-with-a-string-catalog , https://developer.apple.com/documentation/quartzcore/cadisplaylink , https://developer.apple.com/documentation/appkit/nsscreen/displaylink(target:selector:)
- Crates: https://crates.io/api/v1/crates/muda/0.22.3 , https://docs.rs/muda/latest/muda , https://crates.io/api/v1/crates/souvlaki , https://github.com/Sinono3/souvlaki , https://crates.io/api/v1/crates/notify-rust/4.19.1 , https://github.com/hoodie/notify-rust , https://crates.io/crates/objc2-user-notifications , https://crates.io/crates/objc2-media-player
- Reduce Motion API: https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion

## 9. Not verified

- Minimum macOS version supported by egui/eframe 0.38.1 and GPUI 0.3.0 (not stated in the checked sources).
- Whether egui's AccessKit tree reaches every control in a VoiceOver session on macOS 27.2.1 (requires the manual checklist at M4/M5).
- Whether a second eframe root viewport (Preferences window) receives its own AccessKit tree (issue #9342 concerns secondary/immediate viewports; to verify at M4, fallback and re-examination in ADR 0004).
- Quality of dead-key input in French on macOS with egui 0.38.1 (bug #4439 open as of 2026-12-27).
