# 2026-12-27 — Rust Toolchain and Dependency Evidence

- Research date: 2026-12-27
- Question: Which Rust toolchain and which crates are current, maintained, license-compatible and compatible with the pinned toolchain for the G1 architecture?
- Used for: ADR 0001, ADR 0002, ADR 0003, ADR 0005, ADR 0007, ADR 0009, ADR 0011, ADR 0012
- Method: crates.io API (`/api/v1/crates/<name>/versions`, max non-yanked version), official Rust blog, local `rustc --version`, official release pages. All versions verified on 2026-12-27.

## 1. Toolchain

| Fact | Value | Source |
|---|---|---|
| Local compiler | rustc 1.99.1 (58cf8f9c3 2026-10-13), cargo 1.99.1 (5f94df478 2026-08-27) | `rustc --version`, `cargo --version` |
| Local rustup | 1.29.3 (2026-11-02); toolchains `stable` (active) and `1.98.1` | `rustup --version`, `rustup toolchain list` |
| Rust 1.99.1 release | 2026-10-15 | https://blog.rust-lang.org/2026/10/15/Rust-1.99.1/ |
| Later releases | 1.100.0 (2026-11-12), 1.100.1 (2026-11-27), **1.101.0 (2026-12-24, latest stable)** | https://blog.rust-lang.org/releases , https://blog.rust-lang.org/2026/12/24/Rust-1.101.0 |
| Cadence | stable every 6 weeks, occasional point releases | https://rust-lang.github.io/rustup/concepts/channels.html |
| `rust-toolchain.toml` | `[toolchain]` with `channel`, `components`, `targets`, `profile`; `channel` and `path` are mutually exclusive | https://rust-lang.github.io/rustup/overrides.html |
| Target | `aarch64-apple-darwin` is Tier 1 with host tools | https://doc.rust-lang.org/rustc/platform-support.html |
| MSRV convention | Cargo docs: "the simplest policy to support is to always use the latest Rust version"; RFC 3537 notes applications may control their toolchain via `rust-toolchain.toml` | https://doc.rust-lang.org/cargo/reference/rust-version.html , https://rust-lang.github.io/rfcs/3537-msrv-resolver.html |

Consequence: the pinned toolchain for the project is **1.101.0** (installed by rustup at M1 with `rust-toolchain.toml`); all selected crates have a `rust-version` ≤ 1.95, so they are compatible with 1.101.0.

## 2. Core dependencies selected (crates.io API, 2026-12-27)

| Crate | Latest stable (date) | License | `rust-version` | Role |
|---|---|---|---|---|
| egui | 0.38.1 (2026-12-15) | MIT OR Apache-2.0 | 1.95 | UI toolkit |
| eframe | 0.38.1 (2026-12-15) | MIT OR Apache-2.0 | 1.95 | UI shell (wgpu backend, AccessKit) |
| wgpu | 31.0.1 (2026-12-05) | MIT OR Apache-2.0 | 1.87.0 | GPU rendering (pulled by eframe 0.38.1 as wgpu 30.x) |
| winit | 0.31.0-beta.5 (2026-12-08) | Apache-2.0 | 1.88 | Windowing (pulled by eframe as winit 0.30.x) |
| accesskit | 0.25.2 (2026-10-25) | MIT OR Apache-2.0 | 1.87 | Accessibility tree |
| accesskit_winit | 0.34.3 (2026-12-06) | Apache-2.0 | 1.87 | AccessKit adapter for winit (via egui-winit) |
| muda | 0.22.3 (2026-12-17) | Apache-2.0 OR MIT | 1.92 | Native macOS menu bar |
| souvlaki | 0.9.3 (2026-10-27) | MIT | 1.87 | Now Playing and media keys |
| notify-rust | 4.19.1 (2026-12-20) | MIT OR Apache-2.0 | not listed | System notifications (preview-macos-un feature) |
| objc2 | 0.6.5 (2026-10-05) | MIT | 1.71 | Objective-C runtime bindings |
| objc2-app-kit | 0.3.2 (2025-10-04) | Zlib OR Apache-2.0 OR MIT | 1.71 | Narrow macOS accessibility-settings probe (Reduce Motion) |
| objc2-foundation | 0.3.2 (2025-10-04) | MIT | 1.71 | Foundation bindings |
| objc2-media-player | 0.3.2 (2025-10-04) | Zlib OR Apache-2.0 OR MIT | 1.71 | Raw MediaPlayer bindings (alternative to souvlaki) |
| objc2-user-notifications | 0.3.2 (2025-10-04) | Zlib OR Apache-2.0 OR MIT | 1.71 | Raw UNUserNotificationCenter bindings (fallback) |
| tokio | 1.55.0 (2026-12-20) | MIT | 1.85 | Async runtime |
| tokio-util | 0.7.20 (2026-10-09) | MIT | 1.85 | Cancellation tokens |
| async-trait | 0.1.95 (2026-12-26) | MIT OR Apache-2.0 | 1.71 | Object-safe async provider trait |
| reqwest | 0.13.5 (2026-09-08) | MIT OR Apache-2.0 | 1.85 | HTTP client (native-tls on macOS; features listed below) |
| rustls | 0.24.0-dev.4 (2026-12-18) | Apache-2.0 OR ISC OR MIT | 1.85 | Not selected for v1 (no stable 0.24 release on this date) |
| serde | 1.0.230 (2026-12-08) | MIT OR Apache-2.0 | 1.71 | Serialization |
| serde_json | 1.0.157 (2026-12-07) | MIT OR Apache-2.0 | 1.71 | JSON |
| thiserror | 2.0.24 (2026-12-23) | MIT OR Apache-2.0 | 1.77 | Error types at library boundaries |
| anyhow | 1.0.105 (2026-11-23) | MIT OR Apache-2.0 | 1.68 | Error context at application boundary |
| url | 2.5.9 (2026-11-20) | MIT OR Apache-2.0 | 1.63 | URL parsing |
| bytes | 1.12.2 (2026-11-17) | MIT | 1.57 | Byte buffers |
| http | 1.6.0 (2026-12-01) | MIT OR Apache-2.0 | 1.57 | HTTP types (tests/mock) |
| secrecy | 0.10.3 (2024-10-09) | Apache-2.0 OR MIT | 1.60 | Secret wrapper (older release; zeroize used directly) |
| zeroize | 1.9.2 (2026-11-17) | Apache-2.0 OR MIT | 1.85 | Secret memory wiping |
| sha2 | 0.11.3 (2026-11-30) | MIT OR Apache-2.0 | 1.88 | SHA-256 (key fingerprint) |
| md-5 | 0.11.0 (2026-03-27) | MIT OR Apache-2.0 | 1.85 | MD5 (Deezer stream key derivation per prior art) |
| blowfish | 0.10.0 (2026-04-10) | MIT OR Apache-2.0 | 1.85 | Blowfish block cipher |
| cbc | 0.2.1 (2026-05-20) | MIT OR Apache-2.0 | 1.85 | CBC mode (features: alloc, block-padding, default, zeroize) |
| base64 | 0.23.1 (2026-08-04) | MIT OR Apache-2.0 | 1.71.0 | Encoding |
| rand | 0.10.5 (2026-12-09) | MIT OR Apache-2.0 | 1.85 | Randomness (jitter, test fixtures, none in crypto) |
| security-framework | 3.7.0 (2026-02-20) | MIT OR Apache-2.0 | 1.85 | macOS Keychain |
| symphonia | 0.6.1 (2026-08-13) | MPL-2.0 | 1.85 | Audio decoding |
| cpal | 0.18.2 (2026-08-16) | Apache-2.0 | 1.85 | Audio output (CoreAudio) |
| coreaudio-rs | 0.14.2 (2026-04-29) | MIT/Apache-2.0 | not listed | CoreAudio wrapper (dependency of cpal; not used directly) |
| rodio | 0.23.0 (2026-10-11) | MIT OR Apache-2.0 | 1.87 | Not selected (see audio note) |
| lofty | 0.26.0 (2026-12-05) | MIT OR Apache-2.0 | 1.89 | Local file tag reading |
| rubato | 5.1.1 (2026-12-10) | MIT OR Apache-2.0 | 1.87 | Sample-rate conversion |
| rtrb | 0.4.1 (2026-10-25) | MIT OR Apache-2.0 | 1.38 | Lock-free SPSC ring buffer |
| rusqlite | 0.44.0 (2026-12-10) | MIT | 1.89.0 | SQLite bindings (bundled feature) |
| redb | 5.0.1 (2026-12-02) | MIT OR Apache-2.0 | 1.90 | Not selected (pure-Rust KV alternative) |
| directories | 6.0.0 (2025-01-12) | MIT OR Apache-2.0 | not listed | Application Support paths |
| uuid | 1.30.0 (2026-12-22) | Apache-2.0 OR MIT | 1.89.0 | Entity identifiers |
| tempfile | 3.27.0 (2026-03-11) | MIT OR Apache-2.0 | 1.63 | Tests and temporary files |
| tracing | 0.1.45 (2026-12-14) | MIT | 1.71.0 | Structured logging |
| tracing-subscriber | 0.3.24 (2026-12-14) | MIT | 1.71.0 | Log formatting and filtering |
| fluent-bundle | 0.16.0 (2025-05-22) | Apache-2.0 OR MIT | 1.67.0 | Localization (FR/EN) |
| fluent-langneg | 0.14.2 (2025-10-23) | Apache-2.0 OR MIT | not listed | Locale negotiation |
| sys-locale | 0.3.2 (2024-11-01) | MIT OR Apache-2.0 | 1.56 | System locale detection |

## 3. Development, test and CI tooling

| Tool | Version (date) | License | Source |
|---|---|---|---|
| cargo-nextest | 0.9.154 (2026-12-14) | Apache-2.0 OR MIT | https://github.com/nextest-rs/nextest/releases/tag/cargo-nextest-0.9.154 |
| cargo-deny | 0.22.3 (2026-12-03) | MIT OR Apache-2.0 | https://crates.io/crates/cargo-deny , https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.22.3 |
| cargo-audit | 0.23.0 (2026-11-10) | Apache-2.0 OR MIT | https://crates.io/crates/cargo-audit |
| gitleaks | 8.30.1 (2026-03-21) | MIT | https://github.com/gitleaks/gitleaks/releases |
| httpmock | 0.9.1 (2026-12-25) | MIT | https://crates.io/crates/httpmock |
| wiremock | 0.6.5 (2025-08-24) | MIT/Apache-2.0 | https://crates.io/crates/wiremock |
| proptest | 1.12.0 (2026-10-10) | MIT OR Apache-2.0 | https://crates.io/crates/proptest |
| insta | 1.49.0 (2026-10-03) | Apache-2.0 | https://crates.io/crates/insta |
| criterion | 0.8.2 (2026-02-04) | Apache-2.0 OR MIT | https://crates.io/crates/criterion |
| actions/checkout | v7.0.1 (2026-07-20) | MIT | https://github.com/actions/checkout/releases |
| actions-rust-lang/setup-rust-toolchain | v2.0.1 (2026-11-02) | MIT | https://github.com/actions-rust-lang/setup-rust-toolchain/releases |
| dtolnay/rust-toolchain | branch refs (`@stable`, `@1.101.0`) | MIT | https://github.com/dtolnay/rust-toolchain |

Notes:
- `reqwest` 0.13.5 features (crates.io API): `default`, `default-tls`, `native-tls`, `rustls`, `rustls-no-provider`, `native-tls-vendored`, `json`, `stream`, `http2`, `http3`, `cookies`, `gzip`, `brotli`, `zstd`, `charset`, `system-proxy`, `blocking`, `hickory-dns`, `socks`, `form`, `query`, `multipart`. On macOS, `native-tls` uses the system Security framework (no OpenSSL, no bundled TLS engine). `rustls` exists but the only 0.24 release on crates.io on 2026-12-27 is a dev pre-release; no stable 0.24 was selected.
- `rustls` stable line was not verified separately beyond crates.io; not used in v1.
- `gitleaks` repository warns it is feature-complete (security patches only).
- License texts and full transitive trees are checked by `cargo-deny` in CI from M1; the allowlist is set by ADR 0011.

## 4. Not verified

- Exact transitive dependency set, duplicate versions, and final binary/runtime behaviour of these crates (to be verified at M1/M2 builds and CI).
- API signatures beyond what the G1 spikes exercised (see `docs/research/2026-12-27-prototypes.md`).
- `rustls` stable version availability (not used).

## 5. CI check tools — release assets and checksums (verified 2026-12-27, M2 increment 6)

Checked on 2026-12-27 on macOS arm64 with the GitHub releases API and by downloading each asset, computing `shasum -a 256` and running the binary (`--version` / `version`). These are the pinned versions of ADR 0012 and maintainer decision M1-R3, used by `scripts/install-check-tools.sh` and the CI workflows.

| Tool | Version | Official release asset | SHA-256 |
|---|---|---|---|
| cargo-deny | 0.22.3 | `cargo-deny-0.22.3-aarch64-apple-darwin.tar.gz` from <https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.22.3> | `be9bf38764d7b87998a27cd1897e507161bd6ac18fca12609cb292b6853ba4c9` (also published as `.sha256`) |
| cargo-nextest | 0.9.154 | `cargo-nextest-0.9.154-universal-apple-darwin.tar.gz` from <https://github.com/nextest-rs/nextest/releases/tag/cargo-nextest-0.9.154> | `0418664e66de28e13d9e2cf8c3e0db947b2f59c6d5133c593538aef4e23f4ca8` (also published as `.sha256`) |
| gitleaks | 8.30.1 | `gitleaks_8.30.1_darwin_arm64.tar.gz` from <https://github.com/gitleaks/gitleaks/releases/tag/v8.30.1> | `b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5` (from `gitleaks_8.30.1_checksums.txt`) |

Notes:
- The cargo-nextest 0.9.154 release publishes no `aarch64-apple-darwin` tarball (only `universal-apple-darwin`, `.b2` and `.sha256` for macOS); the verified universal tarball is used and reports host `aarch64-apple-darwin` on the reference machine.
- Tarball layouts observed: `cargo-deny-0.22.3-aarch64-apple-darwin/{cargo-deny,LICENSE-*,README.md}`; `cargo-nextest` at the root of its tarball; `gitleaks`, `LICENSE`, `README.md` at the root of its tarball.
- Local verification: `scripts/install-check-tools.sh` downloads the three assets, verifies each SHA-256 (`OK`), installs them and reports `cargo-deny 0.22.3`, `cargo-nextest 0.9.154 (9849ad241 2026-12-14)` and `gitleaks 8.30.1`.
