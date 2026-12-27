# ADR 0003 — Async Runtime and Concurrency Model

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-303, REQ-305, NFR-008; AGENT.md §7.B; ADR 0002, ADR 0004, ADR 0005
- Evidence: `docs/research/2026-12-27-rust-dependencies.md` (tokio 1.55.0, reqwest 0.13.5, tokio-util 0.7.20, rtrb 0.4.1, async-trait 0.1.95); `docs/research/2026-12-27-audio-stack.md` (cpal 0.18.2)

## Context and constraints

- The UI (egui/eframe, ADR 0004) runs on the main thread; it must never block on network or disk (REQ-303).
- Network calls come from providers (HTTP via `reqwest`), local file reads and decoding are blocking CPU work, and audio output runs in a real-time CoreAudio callback that must not allocate, lock or block.
- Track changes, seeks, cancellation and network loss must stop pending work and start new work with bounded retries and no active polling (REQ-303, REQ-305, NFR-008).
- `reqwest` 0.13 is async and built on Tokio; provider traits need object safety, so `async-trait` 0.1.95 is used.
- Memory must stay bounded (streaming bytes, no whole-track buffering, no audio on disk).

## Questions

1. Which runtime or threading model runs the application core and providers?
2. How do UI, core, providers, decoder and audio output communicate?
3. How are cancellation, timeouts, retries and backpressure handled?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Tokio + supervisor task + decode thread + SPSC ring buffer** | Tokio multi-thread runtime in `deezly-app`; single-owner actor for app state; egui main thread communicates through channels; decode on a dedicated thread; real-time callback drained from `rtrb` | Matches reqwest; standard timeouts, cancellation (`CancellationToken`) and timers; no lock in the audio callback; cancellation and backpressure explicit | Tokio is a large dependency (already required by reqwest); async runtime must not leak into UI types |
| B. OS threads and standard channels only | No async runtime; blocking HTTP (custom or blocking client) | Fewer async concepts | `reqwest` still pulls Tokio; ad-hoc thread pools; timeouts/cancellation hand-rolled; disk/network waits waste threads |
| C. smol/async-io runtime | Lightweight runtime | Smaller dependency tree | Smaller HTTP/timeout ecosystem; fewer maintained primitives for this stack |
| D. Everything on the UI thread | Blocking or polled I/O in the frame loop | Simplest mental model | Freezes UI on network/disk; violates REQ-303 |
| Minimal option: one background thread per operation | Thread per request/track | Easy to start | Unbounded thread growth; no shared cancellation; races |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 UI responsiveness and real-time safety | 25 % | No blocking/locking on UI thread or audio callback |
| C2 Cancellation, timeouts, backpressure | 25 % | Bounded work that stops promptly on track change, seek, error |
| C3 Ecosystem maturity | 20 % | Maintained HTTP/TLS/timeouts/cancellation |
| C4 Testability (paused time, injected clocks) | 10 % | Deterministic tests for retries/backoff |
| C5 Dependency weight | 10 % | Transitive size and attack surface |
| C6 Reviewer clarity | 10 % | A reader can follow data flow |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D | E |
|---|---|---|---|---|---|
| C1 (25 %) | 5 | 4 | 4 | 1 | 3 |
| C2 (25 %) | 5 | 2 | 3 | 1 | 2 |
| C3 (20 %) | 5 | 2 | 3 | 2 | 2 |
| C4 (10 %) | 5 | 3 | 3 | 2 | 2 |
| C5 (10 %) | 2 | 3 | 4 | 5 | 4 |
| C6 (10 %) | 4 | 4 | 3 | 5 | 4 |
| **Weighted total** | **4.60** | **2.90** | **3.35** | **2.10** | **2.65** |

## Decision

Adopt **Option A**.

**Runtime and tasks**

- One Tokio multi-thread runtime, created and owned by `deezly-app`; worker threads at Tokio's default (one per core). The runtime handle never appears in `deezly-domain` or `deezly-ui` public types.
- `AppCore` is a single-owner actor: one supervisor task owns application state, queue and playback orchestration. It receives `Command` values from a bounded `tokio::sync::mpsc` channel (capacity 64) through a non-blocking `AppHandle`, and emits `Event` values on a bounded channel (capacity 256). The UI polls events each frame and holds an immutable `ViewModel` snapshot.
- After emitting events that change the view, the core calls an injected `Notifier` (implemented by the UI as `egui::Context::request_repaint`); the core does not depend on egui.
- Commands are acknowledged by events; UI methods never `.await`.

**Timeouts, retries, cancellation**

- Every HTTP request: connect timeout 5 s, total timeout 20 s. All provider operations take a `CancellationToken` (tokio-util 0.7.20); track change, seek, sign-out and quit cancel the corresponding token. Dropping a stream cancels the underlying request.
- Retry policy: at most 3 attempts for idempotent reads; exponential backoff 500 ms × 2 with jitter, capped at 8 s; `429` and `Retry-After` honoured, capped at 30 s; authentication errors are never retried (REQ-604); no background polling loop.
- The only periodic wake-up is a 4 Hz UI timer while a track is playing, to refresh the progress display (display only; no network).

**Playback pipeline (with ADR 0005)**

1. Provider returns a byte stream (async `reqwest` stream for Deezer after in-memory decryption, or a file reader for the local provider) and supports ranged reads for seeking.
2. A bounded byte channel (8 chunks × up to 64 KiB) feeds a dedicated decoder thread running Symphonia. When the channel is full the network stream pauses (backpressure).
3. The decoder writes interleaved `f32` PCM into a lock-free single-producer/single-consumer ring buffer (`rtrb` 0.4.1). Capacity is 2 s of stereo audio at the stream's sample rate (computed at stream start; e.g. 768 KiB at 48 kHz). The decoder blocks when the ring is full.
4. The cpal output callback (real-time thread) only pops samples, applies a smoothed gain, and fills silence on underrun. No allocation, no lock, no logging in the callback.
5. Start of audio: the pipeline starts playback once the ring holds at least 250 ms (local files) or 1 s (network streams); decode continues ahead up to the ring capacity.
6. Seek or track change: cancel the token, drop the pipeline (ring, channel, stream), start a new pipeline. Playback position is anchored to the decoded sample counter, not to cpal timestamps (cpal issue #1398).
7. Pause stops consumption (decoder blocks on a full ring; output is silent); resume continues. End of stream drains the ring and emits `TrackEnded` to the core.

**Safety rules**

- No unbounded channels or buffers in the audio path.
- Blocking work (SQLite via rusqlite, tag reading) runs on `tokio::task::spawn_blocking` or dedicated threads, never on the UI thread or runtime worker threads doing network I/O.
- Panics in worker tasks are converted to error events by the supervisor; no `unwrap`/`expect`/`panic!` in production code (REQ-802).

## Consequences

- Positive: one well-understood runtime already required by HTTP; explicit cancellation and backpressure; deterministic unit tests for retry/backoff with `tokio` paused time; real-time callback safe.
- Negative: Tokio dependency weight (transitive); async-trait boxes futures (minor allocation per call).
- Accepted debt: `rtrb` is a small dependency; its `PopError`/`PushError` mapping is isolated in `deezly-audio`.

## Re-examination conditions

- CPU/memory budgets (NFR-003) are missed because of runtime overhead or ring sizing.
- Underruns or glitches appear in device-change/AirPlay/Bluetooth tests after tuning buffering.
- A provider needs a non-Tokio runtime (not planned).
- UI event delivery becomes a bottleneck (would justify a different wake-up mechanism).

## Sources

- `docs/research/2026-12-27-rust-dependencies.md` (tokio 1.55.0, tokio-util 0.7.20, async-trait 0.1.95, reqwest 0.13.5, rtrb 0.4.1)
- `docs/research/2026-12-27-audio-stack.md` (cpal 0.18.2 error kinds, issue #1398)
- SPEC REQ-303, REQ-305, NFR-008
