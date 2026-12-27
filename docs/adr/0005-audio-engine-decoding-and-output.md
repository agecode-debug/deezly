# ADR 0005 — Audio Engine, Decoding and Output

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-204, REQ-301, REQ-303–REQ-305, REQ-307, REQ-502, NFR-003; AGENT.md §7.B; ADR 0003, ADR 0006, ADR 0015
- Evidence: `docs/research/2026-12-27-audio-stack.md`, `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-prototypes.md`

## Context and constraints

- Audio sources: Deezer streams (MP3 128/320 kbps, FLAC 16/44.1 up to 24-bit/192 kHz per entitlement) delivered encrypted and decrypted in memory by the provider (ADR 0015); local files (FLAC, MP3, AAC-LC in M4A, ALAC in M4A, Ogg Vorbis, WAV).
- Guardrails: streaming audio must never be written to disk (REQ-209, REQ-502); no download or export exists.
- Requirements: play/pause/seek/next/stop (REQ-301), non-blocking commands and prompt cancellation (REQ-303), defined behaviour on output-device changes, sleep/wake, network loss (REQ-304, REQ-305), quality selection (REQ-307).
- Verified facts (2026-12-27): Symphonia 0.6.1 (MPL-2.0, MSRV 1.85) decodes MP3, FLAC, AAC-LC, ALAC, Vorbis, WAV, PCM; MP3/AAC/ALAC/ISO-MP4 are non-default features; Opus is not built in; HE-AAC is unsupported; MP4 gapless is unresolved (#544). cpal 0.18.2 (Apache-2.0, MSRV 1.85, macOS ≥ 14.2) reports device changes through the stream error callback (`DeviceChanged`, `DeviceNotAvailable`, `StreamInvalidated`, `Xrun`); streams on the default device follow device changes; a nominal sample-rate change invalidates the stream and requires a rebuild; unsupported rates return `UnsupportedConfig`. coreaudio-rs 0.14.2 is cpal's low-level dependency. rodio 0.23.0 is mid-rewrite with an open small-buffer issue (#949). rubato 5.1.1 (MIT/Apache, MSRV 1.87) provides streaming resampling. common mp3 decoders.

## Questions

1. Which crates decode and output audio on macOS?
2. How are streaming decryption/delivery, buffering, seeking, device changes and errors handled?
3. Which formats and qualities are supported in v1?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Symphonia + cpal + rubato + rtrb** | Symphonia decodes in memory; our pipeline feeds cpal via a lock-free ring buffer; rubato resamples only when the device rejects the source rate | Formats cover Deezer and local library; device-change semantics documented; pure-Rust decode (no unsafe in our audio crate); active cpal; testable decode in CI | Symphonia lacks Opus/HE-AAC; cpal upstream issues (#1398 timestamps, #1427 buffer bug); explicit pipeline code to maintain |
| B. rodio 0.23.0 on top of cpal | High-level playback library | Less pipeline code | Engine mid-rewrite; open AirPods small-buffer issue #949; seek/device-change control weaker; still needs custom source for decrypting streams |
| C. AVFoundation/AudioToolbox decoders via objc2 | OS-native decoding | Would add HE-AAC/AAC robustness | No verified Rust wrapper found; `unsafe` Objective-C surface; cannot run in CI without hardware; more binding code |
| D. coreaudio-rs direct renderer | CoreAudio HAL directly | Full control over device/rate | More `unsafe` and code; cpal already wraps it; little gain |
| Minimal option: MP3 only | Decode only MP3 via a tiny decoder | Smallest | Misses FLAC (HiFi) and local lossless library; fails REQ-204/REQ-206 |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Format coverage (Deezer + local) | 25 % | MP3, FLAC up to 24/192, AAC-LC/ALAC, Vorbis, WAV |
| C2 Device-change and seeking robustness | 20 % | Defined behaviour per cpal error kinds; seek with range requests |
| C3 CPU, memory and energy fit | 15 % | Streaming decode, bounded buffers, no full-track load |
| C4 Maintenance and ecosystem | 15 % | Active projects, permissive licences, MSRV ≤ 1.101 |
| C5 Safe Rust surface | 15 % | No `unsafe` in our audio crate |
| C6 Testability in CI | 10 % | Synthetic fixtures decode without audio hardware |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D |
|---|---|---|---|---|
| C1 (25 %) | 4 | 4 | 5 | 4 |
| C2 (20 %) | 4 | 2 | 3 | 5 |
| C3 (15 %) | 4 | 3 | 5 | 4 |
| C4 (15 %) | 4 | 2 | 3 | 3 |
| C5 (15 %) | 5 | 4 | 1 | 2 |
| C6 (10 %) | 5 | 3 | 1 | 2 |
| **Weighted total** | **4.25** | **3.05** | **3.30** | **3.55** |

## Decision

Adopt **Option A**.

**Dependencies (exact versions, ADR 0001):** `symphonia = "=0.6.1"` with features `mp3`, `flac`, `aac`, `isomp4`, `alac`, `ogg`, `vorbis`, `wav`, `pcm` (default features kept); `cpal = "=0.18.2"`; `rubato = "=5.1.1"`; `rtrb = "=0.4.1"`; `lofty = "=0.26.0"` for local tag reading (in the local provider, not in `deezly-audio`).

**Supported formats (v1)**

| Source | Formats | Notes |
|---|---|---|
| Local library | FLAC, MP3, AAC-LC (M4A), ALAC (M4A), Ogg Vorbis, WAV | Not supported in v1: Opus, HE-AAC, WMA, DSF/DFF, DRM-protected files |
| Deezer | MP3 128 kbps (Standard), MP3 320 kbps (Better), FLAC (HiFi, 16/44.1 up to 24/192 per subscription entitlement) | Provider maps quality ids; UI offers only declared/entitled qualities (REQ-307) |

**Pipeline (with ADR 0003)**

- Provider exposes `AudioSource`: an async byte stream plus ranged reads (`read_range(start, len)`) when seekable. The local provider reads files (read-only); the Deezer provider returns decrypted bytes (decryption in memory inside the provider).
- `deezly-audio` wraps the source in a seekable, buffered `MediaSource` for Symphonia (sliding window in memory, range fetch on seek): `format.seek(SeekTo::Time…)` works for MP3 and FLAC; a provider that cannot seek reports `seekable = false` and the UI disables seeking for that stream (capability-derived, REQ-106).
- Decoder thread (std thread) decodes packet by packet, converts samples to interleaved `f32`, and writes into the `rtrb` ring buffer; backpressure pauses decoding and network reads (bounded byte channel, ADR 0003).
- Output: cpal default output stream built with the stream's sample rate and channel count when supported; sample format conversion happens in the output callback only when the device is not `F32`. Volume is a software gain in the output stage with 15 ms ramps (no clicks on play/pause/seek). If cpal returns `UnsupportedConfig` for the source rate, or a `StreamInvalidated` occurs (nominal rate change on macOS), the stream is rebuilt at a supported rate (48 kHz preferred, then 44.1 kHz per cpal default ranking) with rubato resampling at the source rate, and playback resumes from the current decoded position.
- Device handling: streams are created on `default_output_device()`. `DeviceChanged`: nothing to rebuild (cpal follows the default device). `DeviceNotAvailable`: pipeline moves to `Paused(DeviceUnavailable)` and resumes when a new default device appears. `StreamInvalidated`: rebuild stream preserving position. `Xrun`: counted, never fatal. cpal timestamps are not used for position (issue #1398). `BufferSize::Default` is used (avoids issue #1427 behaviour around `Fixed`).
- Pause: stop pulling from the ring; decoder blocks when the ring is full; output callback writes silence. Resume: continue. Stop/seek/track change: cancel token, drop pipeline, start new one.
- End of stream: decoder EOF → drain ring → `TrackEnded` event. Gapless playback is not promised in v1 (Symphonia reports gapless for MP3/FLAC/Vorbis/WAV, but the product does not rely on it).
- Audio memory only: ring buffer (≤ 2 s), byte channel (≤ 512 KiB), Symphonia buffers; nothing written to disk for any source. The local provider opens files read-only.

**Error mapping:** unsupported codec/container or corrupt bytes → `ProviderError::InvalidContent` (or `AudioError::Unsupported` before playback, shown as unsupported format); no output device → `Unavailable`; device change handled internally; decode thread crash → error event, no UI crash.

## Consequences

- Positive: one decoding stack for streaming and local files; no unsafe in our audio crate; device changes follow documented cpal semantics; seeking via ranged reads; small bounded memory.
- Negative: Opus and HE-AAC local files are unsupported; gapless is not a feature; MP4 seeking/gapless limits from Symphonia.
- Accepted debt: cpal/rubato configuration constants (buffer sizes, resampler quality) tuned at M4 with measurements; cpal upstream issues tracked.

## Re-examination conditions

- Decode of 24-bit/192 kHz FLAC or FLAC streams shows quality or performance problems (Symphonia).
- cpal device-change handling fails manual checklists (AirPlay, Bluetooth, sample-rate change) without an upstream fix.
- HE-AAC/Opus local files become a requirement (add Opus crate or native decoder ADR).
- Energy or first-sound budgets are missed after tuning buffering and resampling.

## Sources

- `docs/research/2026-12-27-audio-stack.md` (Symphonia 0.6.1 docs, cpal 0.18.2 docs and issues, rodio 0.23.0, rubato 5.1.1, Deezer Help quality pages, pleezer/deezerd prior-art notes)
- crates.io API 2026-12-27: symphonia, cpal, rubato, rtrb, lofty, rodio, coreaudio-rs
