# ADR 0004 — Interface Stack and macOS Integration

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC O1, O5, REQ-101, REQ-103, REQ-106, REQ-306, REQ-701–REQ-706; AGENT.md §7.D; ADR 0002, ADR 0014
- Evidence: `docs/research/2026-12-27-ui-stack-and-macos-integration.md`, `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-prototypes.md`

## Context and constraints

- Mission: a native macOS client written in Rust, "like Spotifast" (maintainer, 2026-12-26); SPEC O1 requires a native macOS application with a Rust core; the UI technology is fixed by this ADR.
- Required macOS behaviour (§7.D, REQ-701–706): complete native menu bar with visible shortcuts, Preferences window, Now Playing and media keys, notifications, dark/light mode following the system, 60/120 Hz smoothness, window management, full keyboard navigation with visible focus, VoiceOver labels and hints for every control, Reduce Motion, contrast, French and English with strings outside code.
- Verified facts (2026-12-27): the reference machine has **no full Xcode** (only CommandLineTools); Swift 6.4.2 compiler present; arm64 Apple M5, macOS 27.2.1; no 120 Hz display attached. egui 0.38.1 (MIT/Apache, rust-version 1.95) includes AccessKit on macOS by default and a wgpu backend; known open gaps: menu-bar entries exposed as buttons (#9084), secondary/immediate viewports have no accessibility tree (#9342), some AccessKit macOS adapter issues, dead keys on macOS (#4439), API pre-1.0. iced 0.14.0 has no accessibility integration in the release. GPUI 0.3.0 requires full Xcode and is pre-1.0. SwiftUI + UniFFI 0.33 (MPL-2.0) gives the strongest native behaviour but requires full Xcode, Swift, a two-language build and partial Swift 6 concurrency support.
- AGENT.md §7.D requires weighted criteria; §6.3 says an option without proof cannot be the main reason for a decision.

## Questions

1. Which UI technology family is used for v1?
2. How are native macOS elements (menus, Now Playing, media keys, notifications, Reduce Motion) reached without hidden debt?
3. What is the language boundary between UI and core?

## Options

| Option | Description | Verified advantages | Verified costs and risks |
|---|---|---|---|
| **A. egui/eframe 0.38.1 + macOS wrapper crates** | Pure-Rust immediate-mode UI on wgpu/Metal; AccessKit enabled; native integration through `muda`, `souvlaki`, `notify-rust`, narrow `objc2-app-kit` module | All-Rust (matches mission and Spotifast); builds with cargo on the reference machine; AccessKit implemented for macOS; system fonts feature; active releases (0.38.1, 2026-12-15) | Pre-1.0 breaking changes; custom-drawn look vs HIG; no native menu bar built in; dead-key bug open; menu-bar accessibility role gap; souvlaki low activity; notify-rust macOS-UN feature marked preview |
| B. Native SwiftUI/AppKit shell + Rust core via UniFFI | SwiftUI app, Rust static library, generated Swift bindings | Best HIG/accessibility/system integration; SwiftUI has all needed APIs (macOS 11+ for Commands/Settings, Now Playing via MediaPlayer, String Catalogs) | Needs full Xcode (absent); two languages and build systems; UniFFI 0.33 MPL-2.0, Swift 6 support partial; deviates from "written in Rust"; higher maintenance cost |
| C. iced 0.14.0 | Rust retained-mode UI | Single language; MIT | **No accessibility support in the released version** (open issue #552); fails REQ-703; no native menu |
| D. GPUI 0.3.0 | Rust UI framework from Zed | AccessKit-backed; active | Requires full Xcode/Metal tools (absent); pre-1.0, breaking changes; no stated minimum macOS |
| E. Tauri/WebView | Web UI in WKWebView, Rust backend | Mature web UI ecosystem | Not native rendering; web accessibility inside a WebView; heavier; diverges from "native Rust" |
| Minimal option: no native integration | egui window only, no menus/Now Playing/notifications | Least work | Fails REQ-306, REQ-701, REQ-704, §7.D; rejected |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Accessibility and native macOS experience | 25 % | VoiceOver, keyboard, focus, menus, HIG, system integration, Reduce Motion |
| C2 Language and mission fit | 20 % | Rust codebase, single toolchain, matches the maintainer's "in Rust like Spotifast" goal |
| C3 Delivery feasibility on the reference machine and CI | 15 % | Builds with the installed tools; no paid or heavy prerequisite |
| C4 Sustainability | 15 % | Release cadence and API stability of the stack and wrappers |
| C5 Performance and footprint | 15 % | Startup, memory, rendering, binary size |
| C6 Reviewer clarity and bridge cost | 10 % | Readable single-language code; small unsafe surface |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D | E |
|---|---|---|---|---|---|
| C1 (25 %) | 3 | 5 | 1 | 3 | 2 |
| C2 (20 %) | 5 | 2 | 5 | 5 | 2 |
| C3 (15 %) | 5 | 2 | 5 | 2 | 3 |
| C4 (15 %) | 2 | 4 | 3 | 1 | 3 |
| C5 (15 %) | 3 | 5 | 4 | 4 | 3 |
| C6 (10 %) | 4 | 3 | 4 | 2 | 2 |
| **Weighted total** | **3.65** | **3.60** | **3.45** | **3.00** | **2.45** |

The scores are an argument aid: A wins narrowly on mission fit and feasibility; B is the fallback if the accessibility checklist fails (see Re-examination).

## Decision

Adopt **Option A: egui/eframe 0.38.1 with the wgpu backend, plus macOS integration crates.**

**eframe configuration** (verified feature names): `default-features = false`, features `accesskit`, `clipboard`, `default_fonts`, `links`, `system_fonts`, `wgpu`. No OpenGL (`glow`) backend. Exact version pinned (`=0.38.1`), upgrades in their own PR.

**macOS integration boundary**

| Need (requirement) | Mechanism | Notes |
|---|---|---|
| Native menu bar: Application, File, Edit, View, Playback, Window, Help; shortcuts visible (REQ-701) | `muda` 0.22.3 (`Menu::init_for_nsapp()`, accelerators) + eframe main-thread glue | Main-thread only; root items are submenus; Cut/Copy/Paste are routed by us to egui text-edit commands because non-native views do not implement the Cocoa responder chain |
| Now Playing info and media keys (REQ-306) | `souvlaki` 0.9.3 (MediaPlayer `MPNowPlayingInfoCenter` / `MPRemoteCommandCenter`) | Low activity; if a required command is missing or the crate stalls, replace it with a narrow `objc2-media-player` module under this ADR |
| System notifications | `notify-rust` 4.19.1 with feature `preview-macos-un` (`UNUserNotificationCenter`) | Requires app bundle (ADR 0013); preview feature risk; fallback narrow `objc2-user-notifications` module under this ADR |
| Reduce Motion (REQ-704) | `objc2-app-kit` 0.3.2 (`NSWorkspace.accessibilityDisplayShouldReduceMotion` + notification), wrapped in safe functions in `deezly-ui/src/macos/` | macOS 10.12+ API verified |
| Windows, full screen, minimum size, light/dark following system | eframe/winit viewport options, `ThemePreference::System`; window state stored in `deezly-store` | Restore size/position (REQ-706) |
| Preferences window (REQ-701) | Second eframe window; must receive its own AccessKit tree | Open issue #9342 on secondary viewports: verify in an M4 prototype before implementing; if VoiceOver cannot reach it, a narrow native window wrapper module under this ADR, or re-examine |
| Typography and look | `system_fonts` feature (egui_system_font_provider), custom theme with light/dark palettes, visible focus ring, contrast checked | HIG fidelity is custom work; M4/M5 checklists |
| 60/120 Hz motion (REQ-704) | On-demand repaint plus an animation scheduler reading `ViewportInfo::monitor_refresh_rate` (added 0.38) and `request_repaint_after`; wgpu present mode configured | No built-in ProMotion scheduler (issue #9292); measured by the NFR protocol; 120 Hz hardware not attached to the reference machine |
| Localisation (REQ-705) | `fluent-bundle` 0.16.0 + `fluent-langneg` 0.14.2 + `sys-locale` 0.3.2; `locales/en.ftl`, `locales/fr.ftl`; language override in Preferences | All user-visible strings outside code |

**Unsafe code**: workspace lint `unsafe_code = "deny"`. Only `deezly-ui/src/macos/` may add `#[allow(unsafe_code)]`, authorised by this ADR, for the narrow `objc2` calls listed above (Reduce Motion and fallbacks for media/notifications if a wrapper fails). Each function carries a `SAFETY` comment and a safe wrapper; unit tests cover the safe wrapper where the system allows.

**Accessibility plan**

- Every control gets an accessible name, role and hint through egui's AccessKit integration; interactive meaning is never conveyed by colour alone (REQ-702).
- Full keyboard navigation: Tab/Shift+Tab focus (supported by egui for interactive widgets), explicit focus ring, logical widget order, Escape closes overlays, shortcuts shown in menus.
- No text rendered as unlabelled canvas pixels for controls.
- Manual VoiceOver + keyboard checklist on every delivered screen (M4 baseline, M5 final).

**Known risks accepted**

- egui API churn (pre-1.0): pinned version, upgrades in isolated PRs with visual checks.
- Dead keys on macOS (egui #4439): search text with dead-key characters may fail; mitigated by paste and ASCII fallback; if not fixed upstream, add a workaround or adopt the native-shell fallback (re-examination).
- Custom-drawn UI must earn HIG fidelity; design tokens and checklists limit drift.
- Wrapper maintenance (souvlaki, notify-rust preview).

## Consequences

- Positive: one Rust codebase and toolchain; builds on the reference machine with cargo only; AccessKit path exists; native menus and media keys reached through maintained crates; low bridge cost.
- Negative: more custom UI work than SwiftUI; pre-1.0 dependency; audio hardware not required for UI tests.
- Accepted debt: three native-integration crates of uneven activity; an escape hatch to a SwiftUI shell remains documented (ADR 0004 is superseded by a new ADR in that case).

## Re-examination conditions

- VoiceOver or keyboard checklist fails on primary screens or Preferences and cannot be fixed in egui/AccessKit.
- Dead-key text input breaks French search without an acceptable workaround.
- 60/120 Hz or startup/memory budgets are missed after tuning.
- egui introduces breaking changes twice in a row that cost more than a native shell.
- `souvlaki` or `notify-rust` stops being maintained or blocks a requirement.

## Sources

- `docs/research/2026-12-27-ui-stack-and-macos-integration.md` (full URLs and dates)
- crates.io API 2026-12-27: eframe 0.38.1 features and dependencies, muda 0.22.3, souvlaki 0.9.3, notify-rust 4.19.1, objc2 0.6.5 / objc2-app-kit 0.3.2, fluent-bundle 0.16.0, fluent-langneg 0.14.2, sys-locale 0.3.2
- Apple: `NSWorkspace.accessibilityDisplayShouldReduceMotion` (macOS 10.12+)
