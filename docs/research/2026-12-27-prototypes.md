# 2026-12-27 — G1 Prototype Results (Isolated Spikes)

- Research date: 2026-12-27
- Question: Do the selected UI and core stacks compile, link and pass minimal behavioural checks on the reference machine before G1 is validated (AGENT.md §5.3)?
- Used for: ADR 0004 (UI stack), ADR 0005 (audio decoding/output), ADR 0007 (Keychain), ADR 0009 (SQLite), ADR 0012 (CI toolchain), `docs/verification/nfr-budgets.md` (binary size baseline), `docs/g1/report.md`
- Rule: spikes live in `spikes/` only, are not product code (R9), hold no credential, no real key and make no network request to a real provider (see `spikes/README.md`).

## 1. Environment

| Item | Value | Source |
|---|---|---|
| Machine | Mac17,3, Apple M5, 24 GB RAM, arm64 | `sysctl`, `system_profiler` (session, 2026-12-27) |
| macOS | 27.2.1 (build 26B131) | `sw_vers` (session, 2026-12-27) |
| Compiler | rustc 1.99.1, cargo 1.99.1 (rustup 1.29.3) | `rustc --version`, `cargo --version` (session, 2026-12-27) |
| Build mode | `cargo build --release --offline` (ui-smoke), `cargo test --offline -- --test-threads=1` (stack-smoke) | commands below |
| Xcode | Not installed (CommandLineTools only) | `xcodebuild` error, 2026-12-27 |

## 2. Spike `spikes/ui-smoke` — eframe 0.38.1 (wgpu, AccessKit)

- Manifest: `eframe = "=0.38.1"`, `default-features = false`, features `accesskit`, `clipboard`, `default_fonts`, `links`, `system_fonts`, `wgpu`.
- First build attempt failed with 3 compile errors; the API of eframe 0.38.1 differs from older releases:
  - `eframe::App::update(&mut self, ctx, frame)` no longer exists; the required method is `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)` (source: `eframe-0.38.1/src/epi.rs` line 197, read in the local cargo registry).
  - `egui::CentralPanel::show` takes `ui: &mut egui::Ui` instead of `ctx` (source: `egui-0.38.1/src/containers/panel.rs` line 1370).
- After adapting `spikes/ui-smoke/src/main.rs` to these signatures, the second build succeeded:

| Measurement | Result |
|---|---|
| `cargo build --release --offline` exit code | 0 (`UI_BUILD_EXIT=0`) |
| Binary | `target/release/ui-smoke`, Mach-O 64-bit executable arm64 |
| Size on disk | 14,883,344 bytes (14.2 MiB; `du -h` reports 14M) |
| Packages resolved in `spikes/ui-smoke/Cargo.lock` | 399 `name = ` entries (direct + transitive) |
| Warnings or errors in final build | None reported |

- Not done (and not claimed): the GUI was **not launched**; no startup time, memory, frame rate, VoiceOver, menu-bar, dark-mode or 120 Hz behaviour was measured. The spike only proves that eframe 0.38.1 with these features compiles and links on this machine.

## 3. Spike `spikes/stack-smoke` — core crates

- Manifest: `symphonia = "=0.6.1"` (features `aac`, `alac`, `flac`, `isomp4`, `mp3`, `ogg`, `pcm`, `vorbis`, `wav`), `cpal = "=0.18.2"`, `rtrb = "=0.4.1"`, `rusqlite = "=0.44.0"` (`bundled`), `security-framework = "=3.7.0"`, `reqwest = "=0.13.5"` (`native-tls`, `json`, `stream`, `http2`, `charset`), `tokio = "=1.55.0"`, `tokio-util = "=0.7.20"`, `async-trait = "=0.1.95"`, `md-5 = "=0.11.0"`, `blowfish = "=0.10.0"`, `cbc = "=0.2.1"` (`alloc`, `block-padding`), `zeroize = "=1.9.2"`.
- Packages resolved in `spikes/stack-smoke/Cargo.lock`: 254 `name = ` entries.
- First two build attempts failed (five compile errors across both attempts: one E0599 and two E0061, then two E0308) and were fixed against the crate sources in the local cargo registry:
  - cpal 0.18.2: `default_output_device` is a method of the `HostTrait` trait (needs `use cpal::traits::{DeviceTrait, HostTrait}`); `build_output_stream` takes `StreamConfig` **by value** (`cpal-0.18.2/src/traits.rs` line 318).
  - security-framework 3.7.0: `set_generic_password(service, account, password)` and `delete_generic_password(service, account)` take `&str`; `generic_password` takes a `PasswordOptions` value built with `PasswordOptions::new_generic_password(service, account)` (`security-framework-3.7.0/src/passwords.rs`).
- Final run (`perl -e 'alarm 420; exec @ARGV' cargo test --offline -- --test-threads=1 --nocapture`), exit code 0:

| Test | Result | Observed detail |
|---|---|---|
| `md5_known_vector` | ok | MD5("abc") matches the published vector |
| `blowfish_cbc_roundtrip` | ok | Synthetic data encrypted and decrypted with Blowfish-CBC/PKCS7; **not** Deezer's scheme |
| `symphonia_decodes_synthetic_wav` | ok | Synthetic 8 kHz mono 16-bit WAV, 800 samples decoded, count matches |
| `cpal_default_output_stream_builds` | ok | Silent stream built: `StreamConfig { channels: 2, sample_rate: 48000, buffer_size: Default }` |
| `sqlite_roundtrip_and_user_version` | ok | In-memory table, insert/select, `PRAGMA user_version` = 1 |
| `keychain_generic_password_roundtrip` | ok | Throw-away service `app.deezly.spike.test.<pid>`, account `probe`: set, read back, delete, read fails after delete |
| `reqwest_client_and_tokio_runtime_build` | ok | Client built with 5 s timeout; no request sent |
| `async_trait_object_and_cancellation_token` | ok | `Arc<dyn Echo>` task returns 2; `CancellationToken` cancels |
| `rtrb_spsc_roundtrip` | ok | One `f32` pushed and popped through the ring buffer |
| `zeroize_compiles` | ok | 16-byte buffer wiped with `Zeroize` |
| **Total** | **10 passed, 0 failed** | finished in 0.09 s |

- The Keychain probe used a synthetic secret (`probe-secret-not-a-real-credential`), and the test asserts that the item is gone after deletion. A read of the login Keychain may have prompted nothing on this machine; the item is not expected to remain.
- Not done: no request to any Deezer or third-party endpoint; no audio file was played through the output stream beyond silence; no decryption of a real Deezer stream (no key exists in the repository); no rubato resampling test (the crate was not added to this spike).

## 4. Conclusion and impact

1. Both stacks build on the reference machine with the pinned toolchain and no full Xcode: eframe 0.38.1 (wgpu, AccessKit, system fonts) and the core crates of ADR 0003, 0005, 0007, 0009, 0015.
2. API drift is real and must be handled at implementation time: eframe 0.38.1 uses `App::ui` + `Ui`-based panels; cpal 0.18.2 takes `StreamConfig` by value and needs its traits in scope; security-framework 3.7.0 uses `PasswordOptions`. ADR 0004, 0005 and 0007 reflect these findings.
3. The release UI spike binary is 14,883,344 bytes (14.2 MiB) **without** product code, icons, localisation or product dependencies beyond eframe; this is the baseline used to justify the package-size budget in `docs/verification/nfr-budgets.md`.
4. No functional performance, energy, accessibility or 120 Hz claim is made from these spikes. All NFR budgets stay unmeasured until M4 (first measurement) per the protocol.

## 5. How to reproduce

```
cd spikes/ui-smoke && cargo build --release --offline && stat -f "%z bytes" target/release/ui-smoke
cd spikes/stack-smoke && perl -e 'alarm 420; exec @ARGV' cargo test --offline -- --test-threads=1 --nocapture
```

`Cargo.lock` files are committed for reproducibility; `target/` directories are ignored (`.gitignore`). The spikes are removed from the product workspace and are not built by CI (ADR 0002, ADR 0012).

## 6. Not verified

- Runtime behaviour of the UI stack (launch, rendering, accessibility tree, menu and media-key crates). The spikes compile these integrations only partially (eframe only).
- Real Deezer stream decryption and key retrieval. **No live request was sent to Deezer during G1.**
- Resampling with rubato and device-change paths of cpal.
- Keychain behaviour inside a sandboxed, ad-hoc-signed app bundle (checklist at M3).
