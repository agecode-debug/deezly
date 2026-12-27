# ADR 0010 — Telemetry and Diagnostics

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-602, REQ-603, NFR-004, NFR-011; AGENT.md §9; ADR 0007, ADR 0009, ADR 0015
- Evidence: `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-deezer-unofficial-interface.md` §4

## Context and constraints

- No telemetry, no remote error reporting, no ads; the app sends network traffic only to providers the user enabled (REQ-603).
- Logs redact secrets and personal data by construction; verbose logging is off by default in release builds (REQ-602).
- Local-first; any future diagnostic option is explicit, opt-in and documented (NFR-004, AGENT.md §9).
- Retained secrets must never reach a log: ARL session cookie, decryption key material, signed media URLs, request headers and bodies (ADR 0007, ADR 0015, AGENT.md R5).
- Logging is structured and level-appropriate (NFR-011, AGENT.md §8.1).
- Verified: tracing 0.1.45 and tracing-subscriber 0.3.24 (MIT, MSRV 1.71, 2026-12-14); zeroize 1.9.2 (Apache-2.0 OR MIT, MSRV 1.85); no telemetry SDK is planned or needed.

## Questions

1. Is there any telemetry or remote reporting?
2. What is logged, where does it go, how is it bounded, and how are secrets kept out?
3. What diagnostics can a user or maintainer obtain?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. No telemetry; local structured logs with redaction by construction** | `tracing` + `tracing-subscriber` to a bounded local log file and stderr; release defaults to `info` for `deezly-*` crates, debug opt-in via `DEEZLY_LOG`; no network, no export feature in v1 | Meets REQ-602/603 exactly; zero third parties; logs stay under the user's control | Support relies on the user reading or sharing a log file; log design must keep secrets out |
| B. Opt-in remote crash/error reporting | Sentry-style SDK sending crash reports after consent | Crash visibility | Adds a third-party processor, a network endpoint, consent UI, privacy notice and secrets; contradicts the default-none philosophy; not justified for v1 |
| C. macOS unified logging (`os_log`) | Log through the system log | Visible in Console.app, central location | Personal data and file paths land in the system log where other tools can read them; hard to bound rotation; redaction harder to prove |
| Minimal option: no logs at all | No logging | Zero risk | Violates REQ-602 (which requires redacting logs) and leaves failures undiagnosable |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Privacy and requirement fit (REQ-602, REQ-603, NFR-004) | 35 % | Default none, local-only, user-controlled |
| C2 Secret safety | 25 % | Redaction by construction, no accidental leak path |
| C3 Troubleshooting value | 15 % | Useful, structured context for failures |
| C4 Dependency and simplicity | 15 % | Small, maintained, few crates |
| C5 Cost and third parties | 10 % | No accounts, no fees, no processors |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (35 %) | 5 | 2 | 4 | 5 |
| C2 (25 %) | 5 | 3 | 2 | 4 |
| C3 (15 %) | 4 | 5 | 4 | 1 |
| C4 (15 %) | 4 | 2 | 4 | 5 |
| C5 (10 %) | 5 | 2 | 5 | 5 |
| **Weighted total** | **4.70** | **2.70** | **3.60** | **4.15** |

## Decision

Adopt **Option A**.

**No telemetry, no remote reporting**

- No analytics, no crash reporter, no update check, no remote configuration, no ads. The only outbound connections are to providers the user enabled: Deezer endpoints (ADR 0015); local provider makes none (REQ-603). A manual network-capture checklist (M5) verifies the full set of destinations during start, browse and playback.

**Logging**

- Crates: `tracing = "=0.1.45"`, `tracing-subscriber = "=0.3.24"` with compact, single-line text output (local time, level, target, message, structured fields).
- Sinks: stderr (useful when launched from a terminal) and a local file `Application Support/app.deezly.music/logs/deezly.log`.
- Rotation: size-based, two files maximum — `deezly.log` and `deezly.log.1`, each capped at 2 MiB; on reaching the cap the current file is renamed to `.1` and a new file is started. Total disk use ≤ 4 MiB. Rotation happens in the logging writer thread, never on the UI or audio thread.
- Levels: release default filter `deezly=info,deezly_provider_deezer=info,warn` for third-party crates. Debug is opt-in through the environment variable `DEEZLY_LOG` (for example `DEEZLY_LOG=deezly=debug`) and is documented for development and support; there is no verbose toggle in release preferences. Trace-level logging of HTTP libraries is always disabled (`reqwest=off,hyper=off,hyper_util=off,tower=off,h2=off`).
- Content rules: log identifiers and counts, never payloads, headers, cookies, query strings, signed URLs, decryption keys or account e-mail. HTTP activity is logged as method, host, path template, status, duration in milliseconds and retry attempt. Provider display strings from the network are not logged.
- Audio and UI threads never log per-sample or per-frame messages.

**Redaction by construction**

- Secret types (`SecretBytes` in ADR 0007, the provider key material in ADR 0015) implement `Debug` as `[REDACTED]` and have no `Display`.
- HTTP client wrappers log only the sanitised request description (method, host, path template); the underlying reqwest/hyper targets are off even when `DEEZLY_LOG=debug`.
- Errors returned to the app have a sanitised `Display`; a URL containing a token is stripped before an error is logged. The cause chain stays available for logic, but only whitelisted fields are logged.
- A panicking thread reaches a hook that logs the panic message and location only (no environment dump, no local variables) and writes to the same log; nothing is sent anywhere.
- Automated tests: unit tests assert that `SecretBytes` and key material render as `[REDACTED]`; a log-capture test exercises a failed authentication and a stream resolution with synthetic secrets at debug level and asserts that no synthetic secret appears in captured output (REQ-602).
- A local log file may still contain track titles and playlist names; it stays in the user's Application Support directory, is deleted on uninstall with the directory, and is not covered by "Clear cache" (ADR 0008).

**Diagnostics available to the user**

- In v1: the log folder path is shown in the About/Diagnostics section; the user can open the folder and share `deezly.log` manually. There is no in-app export, upload or e-mail feature.
- Any future diagnostic export must be explicit, user-initiated, show a preview, be local or opt-in, and be covered by an ADR update before implementation.

## Consequences

- Positive: no third-party data flow; logs bounded to 4 MiB; secret redaction is structural and testable; no account, fee or processor.
- Negative: no crash analytics; support depends on logs a user chooses to share; plain-text logs may contain track titles.
- Accepted debt: log rotation and redaction tests are written in M1; `tracing-appender` is not selected (rotation is a small writer of our own) unless M1 shows a need.

## Re-examination conditions

- A real need for crash telemetry arises: it must be opt-in, documented, and pass a privacy review with a new ADR.
- The log file is found to contain a secret despite redaction tests: treat as a security defect (AGENT.md §9), fix, and revisit the design.
- Support needs exceed what a plain-text log gives (for example a structured bundle): new ADR for an explicit, opt-in export.
- `tracing` 0.1 or `tracing-subscriber` 0.3 stops being maintained.

## Sources

- `docs/research/2026-12-27-rust-dependencies.md` (tracing 0.1.45, tracing-subscriber 0.3.24, zeroize 1.9.2)
- SPEC REQ-602, REQ-603, NFR-004, NFR-011; AGENT.md §8.1, §9
- `docs/research/2026-12-27-deezer-unofficial-interface.md` §4 (redacted logging guardrail)
