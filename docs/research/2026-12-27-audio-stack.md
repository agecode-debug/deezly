# 2026-12-27 — Audio Stack and Deezer Audio Format Evidence

- Research date: 2026-12-27
- Question: Which decoding, resampling and audio-output stack meets the playback requirements on macOS (formats, device changes, seek, cancellation), and what audio formats/qualities must it handle for Deezer and the local library?
- Used for: ADR 0005 (audio engine), ADR 0004 (integration), ADR 0015 (Deezer provider), SPEC 0.2 §6 (quality capability)
- Method: crates.io API, docs.rs and repository sources, Apple developer documentation, Deezer Help pages; prior-art crates are marked secondary.

## 1. Symphonia 0.6.1 (2026-08-13)

- License MPL-2.0; MSRV 1.85; edition 2024 (crate Cargo.toml, docs.rs).
- Features: 29 total, 15 default (`adpcm`, `all-meta`/`ape`/`id3v1`/`id3v2`, `flac`, `mkv`, `ogg`, `pcm`, `vorbis`, `wav`, `opt-simd`). **MP3, AAC, ALAC and ISO/MP4 are not default features** (`mp3`, `aac`, `alac`, `isomp4` must be enabled).
- Codec/container support (README support table):
  - MP3 (`mp3`): Excellent, gapless yes.
  - FLAC (`flac`): Excellent, gapless yes (default).
  - AAC-LC (`aac`): Great, gapless no. Built-in AAC is **LC only**; no HE-AAC/HE-AACv2 feature in 0.6.1.
  - ALAC (`alac`, needs `isomp4`): Great; decoder gapless yes, MP4 demuxer gapless no.
  - Vorbis (`vorbis`+`ogg`): Excellent, gapless yes (default). WAV/PCM: Excellent (default).
  - **Opus is not built into 0.6.1**; a separate `symphonia-opus` 0.1.3 (MPL-2.0) exists.
- Gapless: 0.6 removed `FormatOptions::enable_gapless`; timing comes from container data. ISO/MP4 gapless remains open (issue #544, updated 2026-11-08: `elst` atom ignored, AAC encoder delay not trimmed).
- Streaming API (docs.rs 0.6.1 examples): `symphonia::default::get_probe().probe(&hint, mss, fmt_opts, meta_opts)` → format reader; `default_track(TrackType::Audio)`; `symphonia::default::get_codecs().make_audio_decoder(params, &dec_opts)`; loop `format.next_packet()` (`Ok(None)` at EOF), filter `packet.track_id`, `decoder.decode(&packet)` → generic audio buffer (`samples_interleaved()`, `copy_to_slice_interleaved`).
- Maintenance: 0.6.0 (2026-05-15), 0.6.1 (2026-08-13); no later release on 2026-12-27. No formal maintenance declaration found.
- Sources: https://docs.rs/symphonia/latest/symphonia/default/fn.get_probe.html , https://docs.rs/crate/symphonia/0.6.1/source/README.md , https://github.com/pdeljanov/Symphonia/issues/544 , https://crates.io/crates/symphonia-opus

## 2. cpal 0.18.2 (2026-08-16)

- License Apache-2.0; MSRV 1.85; **minimum macOS 14.2** (loopback requires 14.6+); maintenance "actively-developed". macOS default backend is CoreAudio (`coreaudio-rs 0.14.2`, `objc2-core-audio`, `objc2-audio-toolbox`).
- Device changes are reported through the stream **error callback** (`cpal::ErrorKind`, docs.rs):
  - `DeviceChanged`: default output device changed; streams created on `default_output_device()` follow it; no rebuild required.
  - `DeviceNotAvailable`: no default output left (stream paused) or a device-specific stream's device disappeared.
  - `StreamInvalidated`: reported on any sample-rate change on macOS; the stream must be rebuilt.
  - `Xrun`: CoreAudio processor overload.
  - Streams pinned to a specific device do not follow default-device changes.
- Sample formats: `SampleFormat` is `#[non_exhaustive]` (I8…F64, DSD variants); default config ranking prefers F32/F64 then descending integers; default rates prefer 48 kHz then 44.1 kHz.
- Buffer size: `BufferSize::Default` uses host defaults; `BufferSize::Fixed(FrameCount)` is only a request (may be rounded or vary; on CoreAudio it is a device-level property).
- Sample-rate handling: cpal tries to set the hardware format then `kAudioDevicePropertyNominalSampleRate`; if the rate is outside the device's available ranges it returns `UnsupportedConfig` instead of silently resampling (source `src/host/coreaudio/macos/format.rs`; maintainer comment issue #788, 2026-03-15). CoreAudio's system mixer converts to the device's nominal rate; `AudioConverter`/`AVAudioConverter` or a Rust resampler can convert explicitly.
- Known issues: #1398 (opened 2026-10-12; CoreAudio capture/playback timestamps double-count buffer/latency — do not rely on cpal timestamps); #1427 (reported on macOS 27.0.1: after `BufferSize::Fixed(n)`, later `BufferSize::Default` streams stay at n; closed as completed 2026-11-22 — verify in the pinned release).
- Sources: https://docs.rs/cpal/latest/cpal/enum.ErrorKind.html , https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md , https://github.com/RustAudio/cpal/issues/1398 , /issues/1427 , /issues/788 , /issues/1241

## 3. Alternatives

- **coreaudio-rs 0.14.2** (2026-04-29; MIT/Apache-2.0): thin low-level CoreAudio wrapper, slower cadence, cpal's own dependency; more unsafe code in our workspace.
- **rodio 0.23.0** (2026-10-11; MIT OR Apache-2.0; MSRV 1.87): depends on cpal ^0.18.2, uses Symphonia by default; changelog calls 0.23.0 "a minimal release for users blocked on old cpal version while we are working on a bigger release"; README warns the core engine is being rewritten; open issue #949 (2026-12-03): `open_default_sink` fails on devices with small max buffer (e.g. AirPods range 15..=960 frames at 48 kHz).
- **AVFoundation / AudioToolbox via objc2** (native OS decoders): no Rust wrapper verified in this research; requires `unsafe` Objective-C bindings and cannot run in CI without audio hardware; deferred.
- **rubato 5.1.1** (2026-12-10; MIT OR Apache-2.0; MSRV 1.87): chunked/streaming resampler, FFT default feature.

## 4. CoreAudio facts (Apple documentation)

- Default output changes: `AudioObjectAddPropertyListener` (macOS 10.4+) or `AudioObjectAddPropertyListenerBlock` (10.7+) with selector `kAudioHardwarePropertyDefaultOutputDevice` on `kAudioObjectSystemObject`; the listener only notifies — re-read the selector (https://developer.apple.com/documentation/coreaudio/kaudiohardwarepropertydefaultoutputdevice).
- Sample-rate properties: `kAudioDevicePropertyNominalSampleRate`, `kAudioDevicePropertyAvailableNominalSampleRates`, `kAudioDevicePropertyActualSampleRate`.
- New Swift HAL API `AudioHardwareSystem`/`AudioHardwareDevice` is macOS 15+ (relevant to ADR 0014 minimal OS only; not used by the Rust stack).
- Conversion: `AudioConverter`/`DefaultOutputUnit` (QA1196) or `AVAudioConverter` (TN3136).

## 5. Local library metadata

- **lofty 0.26.0** (2026-12-05; MIT OR Apache-2.0; MSRV 1.89): reads/writes tags for FLAC (Vorbis Comments, ID3v2 read-only), MP3 (ID3v2, ID3v1, APE), MP4/M4A (`ilst`), Ogg Vorbis, Opus; also AAC ADTS, WAV, AIFF, APE, WavPack, MPC, Speex. Source: https://crates.io/crates/lofty , https://github.com/Serial-ATA/lofty-rs/releases/tag/0.26.0

## 6. Deezer audio quality tiers (Deezer Help, public pages)

- Deezer Audio Quality (updated 2026-07-28): desktop tiers **Standard 128 kb/s MP3**, **Better 320 kb/s MP3**, **High Fidelity 1411 kb/s FLAC**; mobile adds Basic 64 kb/s MP3. Free users are limited to Basic or Standard; paid users are limited only by HiFi availability. https://support.deezer.com/hc/en-gb/articles/115003865685
- HiFi help (updated 2026-10-14): the **web player** is listed among HiFi-capable clients; since 2026-10-14 compatible tracks can stream up to **24-bit/192 kHz** FLAC for eligible paid subscribers; availability varies by track, subscription, country, app version, device and connection; historical HiFi catalog is 16-bit/44.1 kHz FLAC. https://support.deezer.com/hc/en-gb/articles/115004588345 , https://newsroom-deezer.com/2026/10/deezer-hifi-24-bit-192-khz/
- Consequence: the decoder must handle MP3 (128/320) and FLAC (16/44.1 up to 24/192). No AAC is needed for Deezer; AAC-LC/ALAC are needed for the local library.

## 7. Deezer stream protection (SECONDARY prior art, not Deezer documentation)

- pleezer::decrypt docs (docs.rs, accessed 2026-12-27): "Deezer uses a striped encryption pattern: content is divided into 2KB blocks; every third block is encrypted; encryption uses Blowfish in CBC mode; a fixed IV is used; the cipher is reset after each block"; the module keeps no decryption keys and requires them externally; supports seeking with block alignment. https://docs.rs/pleezer/latest/pleezer/decrypt/index.html
- deezerd 0.2.0 (2026-11-18): describes "Blowfish/MD5 decryption"; `TrackSession` docs state gateway lookup, media URL and key derivation happen once at construction and each `open()` is a ranged GET against the resolved CDN URL. https://docs.rs/deezerd-client/0.2.0/deezerd_client/deezer/struct.TrackSession.html
- open_deez_nuts ADR 0002: stream decryption key is never in the repository, is fetched at runtime from Deezer's web player and fingerprinted (or supplied by the listener); legal status of stream decryption "not settled". https://github.com/Popoch39/open_deez_nuts/blob/main/docs/adr/0002-private-deezer-api-under-guardrails.md
- This is a proprietary client-side stream obfuscation scheme, not a standard licence-server DRM; it is still treated as a protective technical measure under Deezer's terms (see `docs/compliance/deezer.md` §3.1). Exact key derivation and decryption details must be verified at M3 against a synthetic fixture and the maintainer's own account before the provider is enabled; nothing was tested live at G1.

## 8. Not verified

- Actual decode quality and performance of Symphonia on 24-bit/192 kHz FLAC files (to measure at M4).
- Behaviour of cpal 0.18.2 with AirPlay, Bluetooth and sample-rate changes on macOS 27.2.1 (manual checklist at M4).
- Exact Deezer stream encryption details, key derivation and key source location (M3 spike, maintainer's paid account only).
- Whether cpal issue #1427 is fixed in the pinned 0.18.2 release (the issue says fixed after 0.18.2).
