# Non-Functional Budgets and Measurement Protocol

- Version: 1.0 (proposed at gate G1)
- Date: 2026-12-27
- Status: Proposed — submitted for G1 validation. Quantifies SPEC NFR-003 and REQ-704 (AGENT.md §7.B, §13.2).
- Rule: a budget is a target verified by a dated measurement, not a claim. At G1 no product code exists, so **no product budget has been measured**. The first measurement is taken at M4, the final one at M5. Every result is archived in `docs/verification/` with this protocol, the machine, the macOS version, the commit and the raw data. A missed budget is recorded and fixed, or a new budget is proposed through a SPEC change or an ADR — never dropped silently (R3, R6).

## 1. Reference machine

| Item | Value | Verified |
|---|---|---|
| Machine | Mac17,3, Apple M5, 24 GB unified memory, 10-core GPU | 2026-12-27, `sysctl hw.model hw.memsize`, `system_profiler SPDisplaysDataType` |
| OS | macOS 27.2.1 (build 26B131), arm64 | 2026-12-27, `sw_vers` |
| Display | Built-in Liquid Retina 2560 × 1664; **no 120 Hz display attached** | 2026-12-27, `system_profiler` (no refresh rate reported) |
| Toolchain | Rust 1.101.0 (ADR 0001); release profile, `--locked` | To install at M1 |
| Power | Connected to power for all runs except the energy budget | 2026-12-27, `pmset -g batt` |
| Network | Reference Wi-Fi/Ethernet connection recorded (operator, technology, measured downlink) in each Deezer measurement record | At M4 |
| Session | Only the measured app and the monitoring commands run; no other heavy user app; any deviation is noted in the record | Each run |

Measurements are taken on release builds from a recorded commit (`git rev-parse HEAD`), never on debug builds.

## 2. Instrumentation (`DEEZLY_MEASURE=1`)

- When the environment variable `DEEZLY_MEASURE=1` is set, the app emits one JSON line per event to stderr and appends it to `Application Support/app.deezly.music/logs/measure.log`. Without the variable, nothing is emitted and no time is recorded.
- Events:
  - `start` — first instruction of `main`, monotonic clock origin.
  - `first_frame` — first frame presented with the main window.
  - `ready` — start-up work finished: window shown, store open, view-model populated, controls enabled (no network wait; a signed-out or offline state counts as ready).
  - `first_sound` — first non-silent audio sample handed to the output callback for the current pipeline; fields: `source` (`local` or `deezer`), `format`, `duration_ms_since_command`, `start_threshold_ms`.
  - `frame_stats` — every 10 s while measuring: frame count, frame-interval p50/p95/p99 (microseconds), app work p50/p95 (time spent in `App::ui` plus CPU paint preparation), monitor refresh rate from the viewport info.
  - `track_started` / `track_ended` — for scenario bookkeeping.
- The harness contains no network code and no secret. It is part of `deezly-ui` / `deezly-audio` behind the runtime check and is reviewed in M1.

## 3. External tools

| Tool | Use |
|---|---|
| `/usr/bin/ps -o rss=,%cpu= -p <pid>` | RSS and CPU sampling |
| `/usr/bin/footprint -p <pid>` | `phys_footprint` (includes compressed memory and I/O Kit mappings); the memory budget is expressed on this value |
| `pmset -g batt`, `ioreg -rn AppleSmartBattery` | Battery percentage samples |
| `stat -f "%z"`, `du -sk`, `ditto -c -k`, `hdiutil` | Package size (bundle, compressed archive) |
| `otool -l` | Deployment target check (ADR 0014) |

`powermetrics` requires administrator rights and is not used (REQ-605 philosophy: no admin); energy is measured by battery discharge with a control run.

## 4. Budgets

| ID | Metric | Budget | Scenario | Protocol | Justification |
|---|---|---|---|---|---|
| NFB-01 | Warm start | p50 ≤ 500 ms (p95 recorded) | `ready − start`, second and later launches in the same boot session, release build | P1 | Design rationale (target, not a measured user-study reference): warm launch should feel immediate when switching to the app; 500 ms is half a second on the reference hardware, leaving room for slower Macs. Justified or revised by the M4 measurement. |
| NFB-02 | Cold start | p50 ≤ 1.5 s (p95 recorded) | `ready − start`, first launch after a reboot, before any other app launch | P1 | Design rationale: cold launch pays page-ins and OS service start-up; 1.5 s is three times the warm target and gets the window usable quickly after login. Justified or revised by the M4 measurement. |
| NFB-03 | Memory at rest | `phys_footprint` ≤ 120 MB | Main window shown, idle 60 s, nothing playing, 10 samples 1/s, report median and max | P2 | Envelope for egui/wgpu driver memory, SQLite cache and Tokio worker stacks; the spike binary alone is 14.2 MiB on disk and its runtime footprint is not yet measured. |
| NFB-04 | Memory during playback | `phys_footprint` ≤ 250 MB | 10 min continuous playback (Deezer 320 kb/s MP3 and local FLAC), sample 1/s, report median and max | P3 | Adds decoder state, a ≤ 2 s ring buffer (≈ 768 KiB at 48 kHz stereo `f32`), a ≤ 512 KiB byte channel, album art in memory (≤ 32 MiB LRU) to the rest envelope. |
| NFB-05 | CPU during playback | Mean ≤ 5 % of one core (p95 recorded) | Same run as P3, `ps -o %cpu=` sampled 1/s | P4 | Decode of MP3 320 / FLAC in optimized Rust and an idle UI with a 4 Hz progress repaint should stay in single digits of one core; network and wgpu present dominate. |
| NFB-06 | CPU idle (paused) | Mean ≤ 1 % of one core | Paused, window visible, 5 min, sample 1/s | P4 | Event-driven design: no polling loop (REQ-303, NFR-008); only occasional repaint. |
| NFB-07 | Energy during playback | ≤ 4 percentage points per hour above the control run | 60 min continuous playback on battery (320 kb/s MP3, volume 50 %, built-in output, display off by lock), starting ≥ 80 %; control: 60 min with the app quit, same conditions | P5 | Isolates the app's cost from macOS background drain; 4 points/hour bounds the extra energy of decode, network and idle rendering. Battery capacity and health are recorded. |
| NFB-08 | Fluidity at 60 Hz | Frame interval p95 ≤ 16.7 ms; app work p95 ≤ 8 ms | 60 s scripted interactions (scroll a 500-track list, open search, play/pause, open preferences), display at 60 Hz | P6 | One frame period is 16.67 ms; the app-side work budget is half the period to leave headroom for GPU presentation and the compositor. |
| NFB-09 | Fluidity at 120 Hz | Frame interval p95 ≤ 8.3 ms; app work p95 ≤ 4 ms | Same script on a 120 Hz display | P6 | One frame period is 8.33 ms; half is app work. **Not measurable on the reference machine (no 120 Hz display): not verified; deferred until hardware is available** (REQ-704, AGENT.md §10.2). |
| NFB-10 | First sound, local file | p95 ≤ 500 ms | From play command to `first_sound`, FLAC and MP3 on the internal SSD, 20 trials each | P7 | File open + Symphonia decode + 250 ms start threshold (ADR 0003) + CoreAudio latency; p95 over 20 trials. |
| NFB-11 | First sound, Deezer | p95 ≤ 2 s | From play command to `first_sound`, 320 kb/s MP3 and FLAC, 20 trials each on the reference network | P7 | Adds URL resolution, key availability (already fetched or fetched once), one or two HTTPS round trips and the 1 s network start threshold (ADR 0003). |
| NFB-12 | Package size on disk | `.app` bundle ≤ 60 MB | Release bundle produced by `scripts/bundle.sh` | P8 | G1 baseline: the UI spike release binary measures 14,883,344 bytes (14.2 MiB) before any product code, resources, icon or localisation; 60 MB leaves room for product code and resources while keeping download small. |
| NFB-13 | Package size compressed | ZIP or DMG ≤ 25 MB | Compressed archive of the bundle | P8 | Compression of a Mach-O binary and resources is expected to cut the archive size (estimate to measure at M5, not a fact); the archive excludes the notarization ticket (none in v1). |

## 5. Protocols

### P1 — Start (NFB-01, NFB-02)

1. Build release from the recorded commit; copy `Deezly.app` to `/Applications` or a fixed local folder (record which).
2. Warm series: launch the app, wait for `ready`, quit cleanly; repeat 10 times within the same boot session; record `start`, `first_frame`, `ready`.
3. Cold series: reboot the Mac, log in, wait 2 min for system idle (record the delay), launch once, wait for `ready`, quit; repeat over 5 reboots (5 samples; p50 reported, low sample count stated).
4. Report p50 and p95 of `ready − start` and `first_frame − start` separately for cold and warm.
5. Do not launch the app between reboot and cold launch. Nothing else is automated at login.

### P2 — Memory at rest (NFB-03)

1. Launch with `DEEZLY_MEASURE=1`, leave the main window visible, wait 60 s without interaction (signed out is allowed; record the state; a signed-in idle state is recorded separately).
2. Sample `footprint -p <pid>` and `ps -o rss=` once per second for 10 s.
3. Record median and max `phys_footprint`, median RSS, number of threads (`ps -M`).

### P3 — Memory during playback (NFB-04)

1. Build a 10-track playlist (Deezer 320 kb/s MP3, then local FLAC; two runs).
2. Start playback; after 10 s sample `footprint` and `ps` every second for 10 min (600 samples).
3. Record median and max `phys_footprint`, median RSS; note the quality tier and tracks (no account e-mail in the record).

### P4 — CPU (NFB-05, NFB-06)

1. Playback run: same as P3, sampling `ps -o %cpu=` once per second; also run `top -l 60 -s 10 -pid <pid>` as a cross-check. Report mean, p95 and max of `%cpu` (percentage of one core on macOS `ps`/`top`).
2. Idle run: launch, pause or do not play, window visible, wait 30 s, sample 1/s for 5 min. Report mean and max.
3. Note any animation or hover left active during the run.

### P5 — Energy (NFB-07)

1. Battery ≥ 80 %, on battery, same display brightness (50 %), volume 50 %, built-in speakers or wired headphones (record), Wi-Fi on.
2. Playback run: start the 60 min playlist, lock the screen (display off), record battery percentage every 5 min (`pmset -g batt`).
3. Control run: charge to the same starting percentage band (≥ 80 %, record exact start), quit the app, lock the screen for 60 min, same sampling.
4. Run control and playback back-to-back, same time of day if possible; record start/end percentages, battery health (`ioreg`), temperature notes.
5. Report incremental drain in percentage points per hour (playback minus control); if the control is not comparable (for example the Mac woke for background tasks), repeat.

### P6 — Frame time (NFB-08, NFB-09)

1. Launch with `DEEZLY_MEASURE=1`; display refresh confirmed from the viewport info event (60 Hz on the reference machine).
2. Script: in a library view with 500 local tracks, scroll continuously for 15 s; open search and type 10 characters; start playback and pause; open Preferences and switch a tab; close.
3. `frame_stats` emits p50/p95/p99 of frame interval and app work every 10 s; aggregate over the 60 s run.
4. Repeat on a 120 Hz display when available; until then NFB-09 stays **not verified** and is listed as an open item in M4/M5 reports.

### P7 — First sound (NFB-10, NFB-11)

1. Prepare a playlist of 10 tracks; for local files: FLAC 16/44.1, FLAC 24/192, MP3 320, all on the internal SSD; for Deezer: 320 kb/s MP3 and HiFi FLAC (if the account is entitled).
2. For each trial: ensure the app is warm, the output device is the built-in speakers, press play on the next track, read `first_sound.duration_ms_since_command` from `measure.log`.
3. 20 trials per case (two passes over 10 tracks). Report p50 and p95 per case; record the network technology and a downlink test for the Deezer runs.
4. Note the start threshold used (250 ms local, 1 s network, ADR 0003).

### P8 — Package size (NFB-12, NFB-13)

1. Build the release bundle with `scripts/bundle.sh` from the recorded commit.
2. `du -sk Deezly.app` and `stat` on the main binary; record both.
3. Create a ZIP (`ditto -c -k --sequesterRsrc --keepParent Deezly.app Deezly.zip`) and a DMG (`hdiutil create`); record the smaller archive size and the method used.
4. Record `codesign -dv` output and the absence of `get-task-allow` (ADR 0013).

## 6. Result record template

Each measurement is archived as `docs/verification/YYYY-MM-DD-nfr-<topic>.md`:

- Date, operator, commit hash, build command, toolchain, profile.
- Machine and OS as in §1; deviations from the session rules.
- Budget IDs measured, protocol steps followed, raw samples or a summary table (p50, p95, max, n).
- Result against budget: within / outside / not verified, with the cause of any gap.
- Follow-up: fix, re-measure date, or proposed change to the budget (ADR/SPEC).

## 7. Status at G1

| Budget | Status at 2026-12-27 |
|---|---|
| NFB-01 to NFB-11 | Not measured — no product code exists (AGENT.md §13). First measurement at M4, final at M5. |
| NFB-12 | Baseline only: UI spike release binary 14,883,344 bytes (14.2 MiB, arm64 Mach-O), no product code (`docs/research/2026-12-27-prototypes.md`). Product bundle not measured. |
| NFB-13 | Not measured. |
| NFB-09 (120 Hz) | Not measurable on the reference machine (no 120 Hz display). |

## 8. Re-examination conditions

- First M4 measurement shows a budget is unreachable with the chosen stack: optimise, or propose a revised budget with a dated ADR/SPEC change and the measured floor as justification.
- The reference machine changes or a 120 Hz display becomes available: update §1 and measure NFB-09.
- A new provider or source changes the playback path (for example a lossless-only source): re-check NFB-04, NFB-05, NFB-07, NFB-11.
- Apple or the stack changes idle behaviour (for example wgpu present mode): re-run P4 and P6.

## 9. Sources

- AGENT.md §7.B, §10.2, §13.2; SPEC NFR-003, REQ-704
- `docs/research/2026-12-27-ui-stack-and-macos-integration.md` §1 (reference machine facts)
- `docs/research/2026-12-27-prototypes.md` (spike binary size baseline)
- ADR 0003 (start thresholds, timeouts), ADR 0005 (buffers, resampling), ADR 0013 (bundle), ADR 0014 (platform)
