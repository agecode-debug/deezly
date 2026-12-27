# STATE.md — Deezly

- Last updated: 2026-12-27 (session 7)
- Current phase: Phase 1 — gate G1 (architecture). G0 was validated and closed on 2026-12-27 (decision D1). The G1 dossier is complete. On 2026-12-27 the maintainer approved G1-D3, G1-D4 and G1-D5 (ADRs 0014 and 0013 Accepted); G1-D1 and G1-D2 are still pending because the maintainer asked for the ADR summary and a license explanation first, and the stated public repository conflicts with the private-until-legal-advice rule (question open, see session 7). No product code has been written (AGENT.md §13).
- Session opening note (session 1): `STATE.md`, `SPEC.md`, and ADRs did not exist at session start; the folder contained only `AGENT.md`. The session opened Phase 0 (§12).

## Gate status

| Gate | Status | Date | Reference |
|---|---|---|---|
| G0 — Scope and compliance | Closed by maintainer (decision D1) | 2026-12-27 | `docs/g0/report.md` §7 addendum |
| G1 — Architecture | Dossier submitted; G1-D3, G1-D4, G1-D5 approved; G1-D1 and G1-D2 pending | 2026-12-27 | `docs/g1/report.md` §6 addendum (ADRs 0013 and 0014 Accepted; 0001–0012 and 0015 Proposed) |

## Session log

### 2026-12-26 — Session 1 — Phase 0 (G0)

- Read `AGENT.md`; checked environment (macOS 27.2.1, rustc/cargo, git; folder not a git repository).
- Verified Deezer primary sources (terms last updated 2026-10-27, guidelines, FAQ, Community Manager reply 2026-12-19), researched staff statements and legal playback sources.
- Wrote research notes, `docs/compliance/deezer.md`, G0 deliverables (`docs/g0/project-letter.md`, `SPEC.md` 0.1, `docs/g0/decision.md`, `ROADMAP.md`, `docs/g0/report.md`), repository structure and `CHANGELOG.md`. No product code.

### 2026-12-26 — Session 2 — Goal clarification and conflict signal

- Maintainer clarified the goal: remake the Deezer desktop app in Rust, like Spotifast. Researched Spotifast and unofficial Deezer prior art (ARL session, encrypted media URLs, in-memory decryption).
- Wrote `docs/research/2026-12-26-native-clients-prior-art.md` and `docs/g0/goal-clarification.md`; signalled the conflict with AGENT.md R4; added dated addenda to G0 deliverables. No product code.

### 2026-12-26 — Session 3 — Decision D0 and G0 revision

- Maintainer answered D0 with **Option 2** (amend AGENT.md; unofficial Deezer client under guardrails). Amended `AGENT.md` §1, R4, §7.C with dated note.
- Revised deliverables: `SPEC.md` 0.1.1 (48 REQ, 12 NFR; guardrails REQ-206 to REQ-211), `ROADMAP.md` 0.1.1, compliance §3.1/§6, decision dossier §8 (trajectory E), G0 report, goal clarification §8, CHANGELOG.
- Decisions requested: D1 validate G0, D2 paid Deezer account for M3, D3 neutral public name, D4 secondary providers, D5 git init at G0 validation.

### 2026-12-27 — Session 4 — Project relocation and handoff prompt

- Project folder moved to `/Users/sacha/dev/perso/deezly`; the Freebuff entry `~/.config/freebuff-desktop/local-projects/34d17966-deaf-4c60-bb05-25b38ae9b756` is a symlink to it (do not delete; reopening the project in Freebuff is required if it moves again).
- Added `RESUME_PROMPT.md` (removed in session 5; `STATE.md` is the resume point). No deliverable content or decision changed.

### 2026-12-27 — Session 5 — G0 validation, git initialisation, Phase 1 (G1)

Maintainer request: « valide G0 et fais G1 ».

Done:

- **G0 validated (D1)** and closed; recorded in `docs/g0/report.md` §7.
- **D5 executed**: `git init -b main`; local identity `Sacha <99119244+agecode-debug@users.noreply.github.com>` (changed in session 6); branch `docs/phase-0-g0`; commit `1cdad1a` (`docs(g0): add phase 0 deliverables and gate report`, 17 files, `.gitignore` included); `main` and `docs/phase-0-g0` at the same commit; branch `docs/phase-1-g1` created for this phase. No remote configured; repository stays private until legal advice.
- Re-verified Deezer primary pages on 2026-12-27 before G1: developer terms HTTP 200 ("Last updated: 27 October 2026"), FAQ HTTP 200, audio quality tiers 128/320/1411 kb/s, HiFi web player up to 24-bit/192 kHz (2026-10-14). Recorded in `docs/compliance/deezer.md` §8; classifications unchanged.
- Wrote five research notes dated 2026-12-27: `ui-stack-and-macos-integration`, `rust-dependencies`, `audio-stack`, `platform-distribution-ci`, `deezer-unofficial-interface`.
- Built and ran two isolated spikes in `spikes/` (not product code):
  - `ui-smoke` (eframe `=0.38.1`, wgpu, AccessKit, system fonts): release build succeeds, binary 14,883,344 bytes (14.2 MiB) arm64 Mach-O, 399 packages in `Cargo.lock`. API drift found: `eframe::App::ui(&mut self, ui, frame)` replaces `update`; `CentralPanel::show` takes `&mut Ui`.
  - `stack-smoke` (Symphonia 0.6.1, cpal 0.18.2, rtrb 0.4.1, rusqlite 0.44.0, security-framework 3.7.0, reqwest 0.13.5, tokio 1.55.0, async-trait, md-5, blowfish/cbc, zeroize): **10/10 tests pass** (MD5 vector, synthetic Blowfish-CBC round-trip, synthetic WAV decode, silent cpal stream 2 ch/48 kHz/Default buffer, SQLite `user_version`, Keychain set/read/delete round-trip with throw-away service, reqwest client build, async-trait + cancellation, rtrb, zeroize). API findings: cpal needs `HostTrait`/`DeviceTrait` in scope and takes `StreamConfig` by value; `generic_password` takes `PasswordOptions`.
  - Results: `docs/research/2026-12-27-prototypes.md`. No network request to Deezer; no GUI launched.
- Wrote ADRs **0001–0015**, all status **Proposed**: 0001 Rust 1.101.0 and MSRV policy; 0002 workspace and crate boundaries (10 crates); 0003 Tokio runtime, supervisor actor and audio pipeline concurrency; 0004 egui/eframe 0.38.1 UI and macOS integration; 0005 Symphonia + cpal audio engine; 0006 provider contract and capability model; 0007 authentication and Keychain; 0008 cache policy (bounded metadata cache, no audio/images on disk); 0009 SQLite local storage; 0010 no telemetry, local redacted logs; 0011 license MIT OR Apache-2.0 and dependency allowlist; 0012 tests, benchmarks and CI (`macos-26` arm64); 0013 packaging, ad-hoc signing, sandbox, no updater; 0014 macOS 15+ arm64 only; 0015 unofficial Deezer provider under guardrails.
- Wrote `docs/verification/nfr-budgets.md` (budgets NFB-01 to NFB-13, reference machine Mac17,3 M5 / macOS 27.2.1, `DEEZLY_MEASURE=1` harness, tools, protocols P1–P8, status: nothing measured except the 14.2 MiB spike baseline).
- Wrote `docs/security/threat-model.md` (assets, adversaries, surfaces, 22 threats with mitigations, residual risks, verification map).
- Updated `SPEC.md` to **0.2** (consolidated capability matrix with Deferred/Unsupported statuses, NFR budgets quantified, target architecture §10; still 48 REQ, 12 NFR), `ROADMAP.md` to **0.2** (G0 closed, G1 awaiting), `CHANGELOG.md`, `docs/g0/report.md` §7, `docs/compliance/deezer.md` §8.
- Wrote `docs/g1/report.md` (G1 gate dossier, AGENT.md §11 format) and this STATE.
- No product code written; no secret, key or real credential used.

Key verified facts (session 5):

- Latest stable Rust 1.101.0 (2026-12-24); all selected crates have `rust-version` ≤ 1.95. Toolchain 1.101.0 is pinned in ADR 0001 (installed at M1).
- egui/eframe 0.38.1 (2026-12-15, MIT OR Apache-2.0, MSRV 1.95); AccessKit on macOS; known gaps: dead keys (#4439), menu-bar role (#9084), secondary viewports accessibility (#9342).
- cpal 0.18.2 (macOS ≥ 14.2), Symphonia 0.6.1 (MPL-2.0), rubato 5.1.1, rtrb 0.4.1, lofty 0.26.0, rusqlite 0.44.0 (bundled), security-framework 3.7.0, reqwest 0.13.5 (`native-tls`), tokio 1.55.0, cargo-deny 0.22.3, nextest 0.9.154, gitleaks 8.30.1, httpmock 0.9.1.
- macOS 15 is the oldest release still receiving regular security patches in December 2026; macOS 14 only isolated fixes; macOS 27 is Apple silicon only; macOS 26 was the last Intel release.
- GitHub Actions: `macos-26` / `macos-latest` are arm64 (3-core M1, 7 GB); private repo: $12/month included compute, $0.062/min macOS after; public free.
- Deezer stream protection (prior art only, secondary): striped Blowfish-CBC over 2 KB blocks, every third block encrypted, fixed IV, reset per block, MD5 in key derivation; gateway `gw-light.php`, `media.deezer.com/v1/get_url`, public `api.deezer.com`; all "to verify at M3".

Decisions requested from the maintainer at G1 (`docs/g1/report.md` §2):

1. **G1-D1** — Validate the G1 dossier and move ADRs 0001–0015 from Proposed to Accepted. Default: validate as written.
2. **G1-D2** — Approve the project license (MIT OR Apache-2.0) and the dependency license allowlist (ADR 0011). Default: approve.
3. **G1-D3** — Approve macOS 15.0 minimum, arm64 only (ADR 0014). Default: approve.
4. **G1-D4** — Approve packaging: sandboxed `.app` bundle, ad-hoc signature, no notarization and no updater in v1; Developer ID/notarization later by new ADR (ADR 0013). Default: approve.
5. **G1-D5** — Confirm the paid Deezer account for the M3 dated live check only, never committed or logged (G0 decision D2; ADR 0015). Default: provide at M3.

Open questions and blockers:

- G1 validation pending. No product code before G1 validation.
- Carried unchanged from G0 (not re-decided): D3 neutral public name before any public announcement ("Deezly" stays a working name; bundle id `app.deezly.music` stays stable); D4 secondary providers (pending): local library in M3; OpenSubsonic/Subsonic optional later, not scheduled in M3; Audius deferred.
- Repository is local and private; no remote; no public release before legal advice (Q-C6).
- Not verified at G1: runtime UI behaviour, VoiceOver, start/memory/CPU/energy/frame budgets and first sound (no product code; first measurement M4); 120 Hz (no 120 Hz display on the reference machine); launch on a real macOS 15 machine; ad-hoc signing with Hardened Runtime and sandbox on a CommandLineTools-only machine; Keychain item accessibility class in security-framework 3.7.0 and Keychain inside a sandboxed bundle; minimum macOS of egui/eframe; rubato resampling and cpal device-change paths; the entire Deezer live protocol (gateway methods, media URL shape, key location and extraction, fingerprint, decryption layout, listen report timing, quality ids, entitlement fields, expiry signal) — M3 gate with the maintainer's paid account, outside CI; whether a Developer ID membership exists; actual third-party notice tool.
- Risk: if the M3 live check contradicts a guardrail assumption in ADR 0015, work stops and the divergence is reported (R3, R12).

### 2026-12-27 — Session 6 — Commit identity and history hygiene

Maintainer responses to the open-source convention audit: commits use their GitHub account; no AI attribution trailer in commit messages; DCO sign-off stays planned for M1 (ADR 0011).

Done:

- Repository identity set to `Sacha <99119244+agecode-debug@users.noreply.github.com>` (GitHub account `agecode-debug`, noreply address). The global git configuration was not changed.
- Rewrote the three existing commits to remove the `Generated with Freebuff` trailer and use this address: `20ff52d` → `1cdad1a` (Phase 0), `9d2b521` → `d83d752` (G1 dossier), `cca7e70` → `06a95f3` (G1 audit findings). Messages, trees, and dates are unchanged otherwise; old objects were pruned.
- Updated commit references in `STATE.md`, `CHANGELOG.md`, `docs/g0/report.md`, and `docs/g1/report.md`.
- The uncommitted `README.md` draft is not in the tree; README remains an M1 deliverable (ROADMAP M1 criterion 4).

### 2026-12-27 — Session 7 — Partial G1 answers, license explanation and repository visibility conflict

Maintainer request: summarize ADRs 0001–0015 and explain what the license corresponds to; answers to G1-D3, G1-D4 and G1-D5; answers to the follow-up questions.

Recorded decisions and answers:

- **G1-D3 approved** — macOS 15.0 minimum, arm64 only. ADR 0014 moved from Proposed to Accepted (maintainer decision G1-D3, 2026-12-27).
- **G1-D4 approved** — sandboxed `.app` bundle with four entitlements, ad-hoc signature, no notarization and no updater in v1. ADR 0013 moved from Proposed to Accepted (maintainer decision G1-D4, 2026-12-27).
- **G1-D5 approved** — the maintainer will provide their own paid Deezer account for the M3 dated live check only, never committed or logged.
- **No Apple Developer Program membership** — no Developer ID signing, notarization or Sparkle in v1; the ad-hoc limits of ADR 0013 and G1 report R7 apply. Developer ID stays future work if a membership is obtained (ADR 0013 re-examination condition).
- **No 120 Hz display and no macOS 15 machine** — NFB-09 (120 Hz) stays not measurable; the macOS 15 floor is checked by the deployment target, link inspection and the `macos-15` CI job, not by launching the GUI on macOS 15 (ADR 0014).
- **Repository visibility — conflict raised, not applied** — the maintainer stated twice that the repository will be public ("le dépôt sera public", "Ça sera dépôt public"). This is consistent with AGENT.md §1 ("Le dépôt est public et sert de vitrine d'ingénierie") but conflicts with the dated condition "repository private until legal advice on the unofficial Deezer provider" (G0 report R1 and R5, Q-C6 in `docs/compliance/deezer.md`, ROADMAP M1 criterion 5 and M5 criterion 7, ADR 0012 cost note, ADR 0013 context, ADR 0015 legal and publication section). No rule was changed. Question asked with three options: (a) public after legal advice, as planned (recommended); (b) public now, with the legal and takedown risk accepted in writing and the visibility rules replaced by a new ADR or a dated SPEC.md update (AGENT.md R7; ADR 0013 is Accepted and is not edited) — requires the neutral public name from G0 D3 and the open-source files before public access; CI becomes free on a public repository, so ADR 0012's cost note is revisited; (c) public core repository with the Deezer provider kept out of it (new ADR).
- **G1-D1 and G1-D2 still pending** — the maintainer asked for the summary of ADRs 0001–0015 and a plain-language explanation of the license (MIT OR Apache-2.0, ADR 0011) before approving. ADRs 0001–0012 and 0015 remain Proposed; the G1 gate is not validated; no product code and no M1 work before G1-D1.
- **G0 D3 and D4** — unchanged and still open: D3 neutral public name before any public announcement; D4 secondary providers. The answers "3" and "4" were read as the public-repository statement, not as answers to D3/D4.

Answers given in this session (summary):

- ADRs 0001–0015 summarized one by one (toolchain; workspace; concurrency; interface; audio; provider contract; credentials; cache; storage; telemetry; license; tests and CI; packaging; platform floor; unofficial Deezer provider).
- License explained: dual MIT OR Apache-2.0, at the user's option; permissive licenses allowing use, modification and redistribution with attribution and without warranty; Apache-2.0 adds an express patent licence; separate from the dependency license allowlist enforced by cargo-deny (ADR 0011).

Next action: maintainer answers G1-D1 (validate the G1 dossier and move the remaining ADRs 0001–0012 and 0015 to Accepted) and G1-D2 (license approval), and chooses the repository visibility option (timing). After G1 validation, write the M1 execution plan in `STATE.md` (AGENT.md §3.2) and, once validated, execute M1: install Rust 1.101.0, create the 10-crate workspace skeleton with workspace lints, `.cargo/config.toml` (deployment target 15.0), CI workflow (`macos-26`), license files and open-source drafts (LICENSE-MIT, LICENSE-APACHE, README with unofficial notice, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY), `.gitleaks.toml`, `deny.toml`, traceability table (`docs/verification/traceability.md`), and `scripts/bundle.sh`. No product feature code before the M1 plan is validated.
