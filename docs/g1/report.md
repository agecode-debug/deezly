# G1 Gate Report — Phase 1 (Architecture)

- Date: 2026-12-27
- Phase: Phase 1 — gate G1 (architecture), AGENT.md §13
- Status: Closed — validated by maintainer decisions G1-D1 and G1-D2 on 2026-12-27 (§7 addendum); all ADRs 0001–0016 Accepted. §1–§5 are the dossier as submitted on 2026-12-27; §6 records the first answers; §7 records closure and the repository-visibility decision (ADR 0016). No product code was written for G1; Phase 2 / M1 starts after validation of the M1 plan.

## 1. Summary (five lines)

1. G0 was validated on 2026-12-27 (decision D1, `docs/g0/report.md` §7) and Phase 0 was committed to git (`0fc25b8`; hash after the session 10 history rewrite); this phase produced the architecture dossier only, with no product code.
2. Seventeen ADRs (0001–0017, all **Accepted**, §6–§8) fix the toolchain (Rust 1.101.0), a 10-crate workspace, a Tokio runtime with a single supervisor actor, an egui/eframe 0.38.1 interface with narrow macOS integration crates, Symphonia + cpal + rubato + rtrb audio, a capability-based provider contract, Keychain-only ARL storage, a bounded metadata cache with no audio or images on disk, SQLite storage, no telemetry, the MIT OR Apache-2.0 license, GitHub Actions on `macos-26`, an ad-hoc signed sandboxed bundle without updater, macOS 15+ arm64, the unofficial Deezer provider under guardrails, the public repository without prior legal advice (ADR 0016), and the public name Deezly (ADR 0017).
3. Non-functional budgets are quantified (NFB-01 to NFB-13) with a reproducible protocol in `docs/verification/nfr-budgets.md`; no product budget is measured yet, and the only measured baseline is the UI spike release binary at 14,883,344 bytes (14.2 MiB).
4. Two isolated spikes compile and pass on the reference machine: `ui-smoke` (eframe 0.38.1) builds a release arm64 binary; `stack-smoke` passes 10/10 checks (Keychain round-trip, cpal silent stream, SQLite `user_version`, Symphonia WAV decode, MD5, synthetic Blowfish-CBC, Tokio/reqwest/async-trait/rtrb/zeroize). No request was sent to Deezer.
5. `SPEC.md` 0.2 (48 REQ, 12 NFR, consolidated capability matrix, target architecture), the threat model, `ROADMAP.md` 0.2, and the G0 and compliance addenda are ready; the maintainer is asked to validate G1 and accept ADRs 0001–0015 (answers received: §6).

## 2. Decisions requested from the maintainer

| # | Decision | Options | Default recommendation |
|---|---|---|---|
| G1-D1 | Validate the G1 dossier and move ADRs 0001–0015 to Accepted | Validate as written / request changes / reject an ADR | **Validate as written** and accept ADRs 0001–0015 |
| G1-D2 | Project license and dependency policy (ADR 0011) | Approve MIT OR Apache-2.0 with the allowlist (MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2/3-Clause, ISC, Zlib, MPL-2.0, Unicode-3.0, CC0-1.0) / choose another license / change the allowlist | **Approve** ADR 0011 as written |
| G1-D3 | Platform floor (ADR 0014) | macOS 15+ arm64 only / macOS 26+ / macOS 15+ universal | **Approve** macOS 15.0 minimum, arm64 only |
| G1-D4 | Packaging and updates for v1 (ADR 0013) | Sandboxed `.app` bundle with four entitlements, ad-hoc signature, no notarization and no updater in v1; Developer ID, notarization and Sparkle later by new ADR / obtain Developer ID now / Mac App Store | **Approve** ADR 0013 as written |
| G1-D5 | Deezer paid account for the M3 dated live check (carried from G0 decision D2) | Maintainer provides their own paid account for the M3 manual check only, never committed or logged / no account available, Deezer live checks stay unchecked | **Provide at M3**; required to pass the M3 gate |

Carried unchanged from G0 and not re-opened here: D3 (neutral public name before any public announcement; "Deezly" is a working name) and D4 (secondary providers, pending: local library in M3; OpenSubsonic/Subsonic optional later, not scheduled in M3; Audius deferred).

## 3. Evidence — deliverables and verification status

| Deliverable (AGENT.md §13) | Path | Status |
|---|---|---|
| 1. ADRs 0001–0017, all Accepted (§6–§8) | `docs/adr/0001-…` to `0017-public-product-name-deezly.md` | Written 2026-12-27; each has context, questions, ≥ 2 credible options plus a minimal option, weighted criteria defined before scoring, scoring, decision, consequences, re-examination conditions, sources |
| 2. NFR budgets and measurement protocol | `docs/verification/nfr-budgets.md` | Written 2026-12-27: 13 budgets, reference machine, tools, `DEEZLY_MEASURE=1`, protocols P1–P8, record template, status |
| 3. SPEC 0.2 | `SPEC.md` | Written 2026-12-27: consolidated matrix (§6), quantified NFRs (§7), target architecture one page (§10); 48 REQ, 12 NFR unchanged |
| 4. Threat model | `docs/security/threat-model.md` | Written 2026-12-27: assets, adversaries, surfaces, 22 threats, residual risks, verification map |
| 5. Prototype results | `docs/research/2026-12-27-prototypes.md`, `spikes/README.md`, `spikes/ui-smoke/`, `spikes/stack-smoke/` | Written and run 2026-12-27 |
| 6. ROADMAP, STATE, open questions | `ROADMAP.md` 0.2, `STATE.md` (session 8), §4 of this report and §6–§7 addenda | Updated 2026-12-27 |
| Research notes feeding the ADRs | `docs/research/2026-12-27-ui-stack-and-macos-integration.md`, `-rust-dependencies.md`, `-audio-stack.md`, `-platform-distribution-ci.md`, `-deezer-unofficial-interface.md` | Written 2026-12-27 with URLs, consultation dates and "Not verified" sections |
| G0 validation addendum | `docs/g0/report.md` §7 | Written 2026-12-27 |
| Deezer G1 re-verification | `docs/compliance/deezer.md` §8 | Written 2026-12-27 |
| Changelog | `CHANGELOG.md` | Updated 2026-12-27 |

### Verification record (what was checked, what was not)

- **Verified directly on 2026-12-27 (primary sources)**: crates.io API for the version, license and `rust-version` of every selected crate; local cargo registry sources for the signatures that failed at first compile (`eframe-0.38.1/src/epi.rs`, `egui-0.38.1/src/containers/panel.rs`, `cpal-0.18.2/src/traits.rs`, `security-framework-3.7.0/src/passwords.rs` and `passwords_options.rs`); Rust release pages; Apple developer documentation (notarization, sandbox, entitlements, Reduce Motion); GitHub documentation and runner images (labels, images, billing); Deezer developer terms (HTTP 200, "Last updated: 27 October 2026"), Deezer FAQ and Deezer Help audio-quality and HiFi pages; project repositories and issue trackers for egui, AccessKit, cpal, Symphonia, rodio, Sparkle, UniFFI, iced, GPUI, muda, souvlaki, notify-rust.
- **Verified locally (spikes, 2026-12-27)**: `spikes/ui-smoke`: first attempt failed with 3 compile errors, fixed, `cargo build --release --offline` exit 0, binary `Mach-O 64-bit executable arm64`, 14,883,344 bytes, 399 resolved packages. `spikes/stack-smoke`: first two attempts failed with 6 compile errors, fixed, `cargo test --offline -- --test-threads=1` exit 0, **10 passed, 0 failed**, including a cpal silent output stream (`channels: 2, sample_rate: 48000, buffer_size: Default`) and a Keychain set/read/delete round-trip on a throw-away service (item gone after delete).
- **Checked on the documents (2026-12-27)**: fifteen ADR files present with status Proposed; every ADR has options, weighted criteria and re-examination sections; `SPEC.md` still holds 48 `REQ-xxx` and 12 `NFR-xxx`; each REQ and NFR is cited in `ROADMAP.md`; references to existing files resolve (`scripts/bundle.sh`, `packaging/entitlements.plist` and `docs/verification/traceability.md` are planned M1 files); `.gitignore` excludes `target/`, `spikes/**/target/` and `.DS_Store`; no secret, real key or real credential is present in the repository; spikes hold synthetic values only; `git status` clean after the G1 commit.
- **Not verified (no product code exists at G1)**: runtime behaviour of the UI stack (launch, rendering, AccessKit tree, menus, media keys), all NFR-003 budgets, first sound, 120 Hz smoothness (reference machine has no 120 Hz display), VoiceOver and keyboard navigation, launch on a real macOS 15 machine, ad-hoc signing with Hardened Runtime and sandbox on a CommandLineTools-only machine, Keychain item accessibility class and Keychain inside a sandboxed bundle, rubato resampling and cpal device-change paths, minimum macOS of egui/eframe, and the entire live Deezer protocol (gateway methods, media request, key retrieval and fingerprint, decryption layout, listen-report call, quality ids, entitlement fields, session-expiry signal, rate-limit responses). **No request was sent to Deezer during G1**; no ARL, key or account was used.

## 4. Risks and open questions

- **R1 — Legal and account risk (accepted by D0)**: the undocumented Deezer interface is Forbidden by Deezer terms and used under the dated maintainer decision and AGENT.md R4; account suspension, endpoint breakage and takedown risk remain; legal advice (Q-C6) was required before any public release; superseded by the dated maintainer decision in §7 and ADR 0016 (repository public without prior legal advice, risk accepted).
- **R2 — Unverified Deezer protocol**: every private-interface detail is documented from secondary prior art only. M3 gate: a dated record must verify endpoints, key retrieval, fingerprint, decryption (synthetic fixture + one real track), listen report, quality ids, entitlement and expiry with the maintainer's paid account (D2). If any finding contradicts ADR 0015 or a guardrail, work stops and the divergence is reported (R3, R12).
- **R3 — Public API dependence for catalogue and search**: `api.deezer.com` availability is uncertain (30-second previews Uncertain; unauthenticated access may change in January 2027, unconfirmed). The provider returns `Unavailable` and shows fresh cached metadata if available; no private catalogue endpoint is added without an ADR.
- **R4 — UI stack risk (egui 0.38.1, pre-1.0)**: API drift already shown by the spike (`App::ui`, `Ui`-based panels); open gaps: dead keys on macOS (#4439), menu-bar accessibility role (#9084), secondary viewports without an AccessKit tree (#9342, affects the Preferences window), wrapper crates of uneven activity (`souvlaki`, `notify-rust` preview feature). Re-examination conditions are in ADR 0004; the SwiftUI shell with UniFFI is the documented fallback.
- **R5 — Budgets unmeasured**: all NFR budgets are targets until M4/M5; NFB-09 (120 Hz) cannot be measured on the reference machine; the macOS 15 floor is checked by deployment target, link inspection and a `macos-15` CI job, not yet by launching on macOS 15 hardware.
- **R6 — CI cost on a private repository**: $12/month included compute on GitHub Free, $0.062/min macOS after; target is a typical `ci` run under 10 minutes (about $0.62), so pushes are batched and concurrent runs cancelled; the M1 PR measures the real duration. Superseded by §7 and ADR 0016: the repository is public, so standard runners are free; the M1 PR still measures duration.
- **R7 — Distribution limits of ad-hoc signing**: other Macs block ad-hoc builds through Gatekeeper; no notarization and no auto-update in v1; stated in release notes; a Developer ID membership ($99/year) and a new ADR are needed for signed releases.
- **R8 — Branding**: "Deezly" is derived from "Deezer"; the neutral public name previously required before any public announcement (G0 D3) was superseded on 2026-12-27: public name Deezly kept, brand and trademark risk accepted (ADR 0017, §8); bundle identifier `app.deezly.music` stays stable across any future rename.
- **R9 — Dependencies**: MPL-2.0 (Symphonia) allowed for unmodified crates; three native-integration crates and audio crates to watch via cargo-deny advisories; transitive tree (399 packages with UI stack in the spike) reviewed at M1.
- **Open questions**: D3 answered in `STATE.md` session 9: public product name Deezly kept (ADR 0017, brand risk accepted); D4 secondary providers (local library in M3; OpenSubsonic optional later; Audius deferred); choice of the third-party notice tool and the cache action at M1/M5. Answered on 2026-12-27 (§6–§7): G1-D1 to G1-D5; repository visibility (public without prior legal advice, ADR 0016); no Apple Developer Program membership; no 120 Hz display and no macOS 15 machine.

## 5. Next action

The maintainer reviews this dossier and answers G1-D1 to G1-D5 (at submission; answers received in §6–§7; G1 validation moved ADRs 0001–0012 and 0015 to Accepted). After validation, the agent writes the M1 plan in `STATE.md` (AGENT.md §3.2) and, once validated, starts M1: install Rust 1.101.0, create the 10-crate workspace skeleton with workspace lints, `.cargo/config.toml` (deployment target 15.0), the `macos-26` CI workflow, license files and open-source drafts, `deny.toml`, `.gitleaks.toml`, the traceability table and `scripts/bundle.sh`. No product code before G1 validation.

## 6. Addendum — maintainer answers (2026-12-27, session 7)

On 2026-12-27 the maintainer answered part of the decisions in §2:

- **G1-D3 approved** — macOS 15.0 minimum, arm64 only. ADR 0014 moved from Proposed to Accepted.
- **G1-D4 approved** — sandboxed `.app` bundle with four entitlements, ad-hoc signature, no notarization and no updater in v1. ADR 0013 moved from Proposed to Accepted.
- **G1-D5 approved** — the maintainer will provide their own paid Deezer account for the M3 dated live check only; never committed or logged.
- **G1-D1 and G1-D2 were still pending on 2026-12-27 (session 7)**: the maintainer asked for a summary of ADRs 0001–0015 and a plain-language explanation of the license (MIT OR Apache-2.0) before approving. ADRs 0001–0012 and 0015 remained Proposed; the G1 gate was not validated yet (resolved in §7).
- Follow-up answers: **no Apple Developer Program membership** (no Developer ID, notarization or Sparkle in v1; the ad-hoc limits of R7 and ADR 0013 apply); **no 120 Hz display and no macOS 15 machine** (NFB-09 stays not measurable; the macOS 15 floor relies on the deployment target, link inspection and the `macos-15` CI job, not on a GUI launch on macOS 15).
- **Repository visibility — conflict raised, question pending (resolved in §7)**: the maintainer stated that the repository will be public. This is consistent with AGENT.md §1 ("Le dépôt est public et sert de vitrine d'ingénierie") but conflicts with the dated condition "repository private until legal advice on the unofficial Deezer provider" (G0 report R1 and R5, Q-C6 in `docs/compliance/deezer.md`, ROADMAP M1 criterion 5 and M5 criterion 7, ADR 0012 cost note, ADR 0013 context, ADR 0015). No rule was changed. Options put to the maintainer: (a) public after legal advice, as planned (recommended); (b) public now, with the legal and takedown risk accepted in writing and the visibility rules replaced by a new ADR or a dated SPEC.md update (AGENT.md R7; ADR 0013 is Accepted and is not edited) — the open-source files (README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, LICENSE) and the neutral public name (G0 D3) are needed before public access, and CI becomes free on a public repository (ADR 0012 cost note revisited); (c) public core repository with the Deezer provider kept out of it (new ADR).

## 7. Addendum — G1 closure and repository visibility (2026-12-27, session 8)

On 2026-12-27 the maintainer answered the remaining questions:

- **G1-D1 validated as written** — the G1 dossier is validated; ADRs 0001–0012 and 0015 moved to Accepted (ADR 0011 under G1-D1 and G1-D2; ADRs 0013 and 0014 were already Accepted under G1-D4 and G1-D3). Gate **G1 is closed**.
- **G1-D2 approved** — project license MIT OR Apache-2.0 and dependency license allowlist (ADR 0011).
- **Repository visibility** — the maintainer stated that they have no legal advice and chose to make the repository public immediately, without prior legal advice. ADR 0016 (`docs/adr/0016-public-repository-without-prior-legal-advice.md`) records the dated accepted-risk decision and supersedes the private-until-legal-advice clauses. Opening conditions: the open-source files required by AGENT.md §8.4, the neutral public name (G0 D3), and a full-history secret scan (ADR 0016). Public binary release remains governed by ADR 0013.
- **Legal advice (Q-C6)** — explained to the maintainer as a written opinion from a lawyer; not obtained; stays open as "not obtained" in `docs/compliance/deezer.md` §9.
- **Spotifast precedent** — the prior-art note (`docs/research/2026-12-26-native-clients-prior-art.md`) shows Spotifast is a public MIT-licensed Rust Spotify client that relies on librespot, and public unofficial Deezer players also exist; this is precedent, not a legal guarantee.
- **Next step** — the M1 plan is written in `STATE.md` (session 8) and awaits maintainer validation. The repository opening happens in M1 after the §8.4 files and the neutral name exist.

## 8. Addendum — public product name (2026-12-27, session 9)

- **D3 answered**: the maintainer keeps "Deezly" as the public product name (ADR 0017); brand and trademark risk accepted; unofficial, non-affiliated notice and no Deezer logo unchanged. The M1 plan was validated the same day (`STATE.md` session 9); M1 execution started. M1 status, evidence and deviations are in `docs/verification/m1-report.md`.
