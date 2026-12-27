# STATE.md — Deezly

- Last updated: 2026-12-27 (session 9)
- Current phase: Phase 2 — M1 (skeleton, CI and tooling), **ready to close — to ratify** (all M1 exit criteria met; closing report `docs/verification/m1-report.md`; maintainer ratification pending, decisions M1-R1 to M1-R4). G0 and G1 are closed (2026-12-27); ADRs 0001–0017 are Accepted. Public product name: Deezly (ADR 0017, brand risk accepted); repository public without prior legal advice (ADR 0016): <https://github.com/agecode-debug/deezly>; contact channel: GitHub account `agecode-debug` (private vulnerability reporting enabled). No product feature code has been written (AGENT.md §13); M1 provides the empty workspace skeleton, open-source files, CI, branch protection and bundle script.
- Session opening note (session 1): `STATE.md`, `SPEC.md`, and ADRs did not exist at session start; the folder contained only `AGENT.md`. The session opened Phase 0 (§12).

## Gate status

| Gate | Status | Date | Reference |
|---|---|---|---|
| G0 — Scope and compliance | Closed by maintainer (decision D1) | 2026-12-27 | `docs/g0/report.md` §7 addendum |
| G1 — Architecture | Closed by maintainer (decisions G1-D1 and G1-D2) | 2026-12-27 | `docs/g1/report.md` §7–§8 addenda (ADRs 0001–0017 Accepted) |

## M1 execution plan — validated by the maintainer on 2026-12-27 (written 2026-12-27, session 8)

- Status: **Validated by the maintainer on 2026-12-27** (`M1 validé`; `STATE.md` session 9); increments 1–6 executed; **ready to close — maintainer ratification pending**. Closing report with evidence, deviations and decisions M1-R1 to M1-R4: `docs/verification/m1-report.md`.
- Objective: close the Phase 2 bootstrap — a buildable, checked, documented empty product skeleton that follows the accepted ADRs, with the open-source files in place and the repository opened publicly under ADR 0016.
- Inputs required from the maintainer before the public-opening increment: (1) public product name: answered — "Deezly" kept (ADR 0017); (2) contact/reporting channel: default GitHub account `agecode-debug` and GitHub private vulnerability reporting (recommended in session 9; the maintainer may replace it with an e-mail address); (3) validation: received.
- Scope: toolchain pin, workspace skeleton, lints, licence and secret gates, open-source files, CI workflows, traceability table, bundle script; no product feature code beyond empty crates and binary; no Deezer request; no binary release.

### Increments

1. **Toolchain and workspace skeleton**
   - Install Rust 1.101.0 with rustup on the reference machine; add `rust-toolchain.toml` (channel 1.101.0, profile minimal, components rustfmt + clippy, target aarch64-apple-darwin).
   - Workspace `Cargo.toml`: edition 2024, resolver 3, rust-version 1.101, `license = "MIT OR Apache-2.0"`, workspace lints of ADR 0012; 10 empty crates per ADR 0002 (`deezly-domain`, `-provider-contract`, `-provider-fake`, `-provider-local`, `-provider-deezer`, `-audio`, `-store`, `-keychain`, `-app`, `-ui` with binary `deezly`), each with a doc comment, minimal module layout and the dependency rules of ADR 0002.
   - `.cargo/config.toml` (`MACOSX_DEPLOYMENT_TARGET = "15.0"`), `rustfmt.toml`, `clippy.toml` (test allowances and documented allow list of ADR 0012).
   - Evidence: initial `Cargo.lock` generated and committed; `cargo build --workspace --locked`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` pass locally; `cargo metadata` shows the crate names.
2. **Dependency, licence and secret gates**
   - `deny.toml` (allowlist, advisories, bans, sources of ADR 0011), `.gitleaks.toml` (no allowlisted real-looking secret); `LICENSE-MIT`, `LICENSE-APACHE` (verbatim texts); `CHANGELOG.md` entry.
   - Evidence: `cargo deny check` and `gitleaks git --redact` pass locally; no secret in history.
3. **Open-source files**
   - `README.md` (neutral public name once D3 is chosen, three-sentence description, honest status, prerequisites, development start, short architecture, links to SPEC/ADR/ROADMAP, compliance and non-affiliation notice, license section "MIT OR Apache-2.0, at your option"); `CONTRIBUTING.md` (setup, verification commands, branch and commit conventions, ADR process, DCO sign-off, PR expectations); `CODE_OF_CONDUCT.md` (Contributor Covenant with the real contact channel); `SECURITY.md` (supported versions, real reporting channel, no invented response delays).
   - Evidence: files exist, internal links resolve, unofficial notice and risks stated (REQ-211).
4. **Public opening (ADR 0016)**
   - Preconditions: increments 1–3 done; public name Deezly (ADR 0017); contact channel GitHub account `agecode-debug` by default (session 9); full-history `gitleaks git` clean; plan validated.
   - Create the public GitHub repository `agecode-debug/deezly`, push `main` and the M1 branch for a pull request, record the URL and visibility change in `STATE.md` and `README.md`.
5. **CI and branch workflow**
   - `.github/workflows/ci.yml` (single job `ci` on `macos-26` arm64: checkout with full history, pinned toolchain, fmt, clippy, nextest, doctest, doc with `-D warnings`, cargo-deny, gitleaks; concurrency cancel-in-progress; `contents: read`); `.github/workflows/min-os.yml` (`workflow_dispatch` and tags `v*`, `macos-15` arm64); PR title check; action and cache versions verified at implementation time.
   - Open the first pull request on the public repository, enable branch protection on `main` (required check `ci`, linear history, pull request required), verify the public CI run, measure the real `ci` duration.
   - Evidence: CI green on the first PR; run duration and cost recorded (public repository: free standard runners).
6. **Traceability and bundle**
   - `docs/verification/traceability.md`: all 48 REQ and 12 NFR mapped to planned tests or manual checklists (AGENT.md §10.1), with current status "planned".
   - `scripts/bundle.sh`, `packaging/entitlements.plist` (four entitlements of ADR 0013), Info.plist fields from ADR 0013; build the release binary of the empty app, assemble `Deezly.app` with the working name, ad-hoc sign with `--options runtime` and entitlements, run `codesign --verify --strict` and `codesign -d --entitlements :-`, archive the output; check `otool -l` minimum OS = 15.0 (ADR 0014). If ad-hoc signing with Hardened Runtime or sandbox fails on the CommandLineTools-only machine, record the failure and resolve it before M5 (ADR 0013).
   - Evidence: script runs, verification outputs archived in `docs/verification/m1-bundle-check.md`.

### Expected evidence and checks

- All M1 exit criteria of `ROADMAP.md` demonstrated one by one; local build, fmt, clippy and doc clean; cargo-deny and gitleaks pass; public repository opened after the conditions of ADR 0016 (increment 4); CI green on the first pull request (increment 5); the traceability table covers 48 REQ and 12 NFR; codesign and otool outputs archived (increment 6).
- Tests: no product logic yet; tests are the dependency-boundary skeleton checks and CI gates; no network access, no real credentials.

### Risks and open points

- Toolchain download and clean build time on a 3-core runner: measure on the first PR; adjust caching (verified action) if needed.
- Ad-hoc signing with `--options runtime` and sandbox on a CommandLineTools-only machine: unverified until increment 6.
- Public name (D3): settled — Deezly (ADR 0017). Contact channel: GitHub account `agecode-debug` by default; replace with an e-mail address if the maintainer prefers.
- Public exposure starts with the push (ADR 0016): accepted maintainer risk; if a complaint arrives, follow the ADR 0016 re-examination conditions.
- Action and cache versions: verify at implementation time (ADR 0012).
- No product feature code in M1; no Deezer live request; no binary release.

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

### 2026-12-27 — Session 8 — G1 closure, license approval and public repository decision

Maintainer answers: G1-D1 validated as written; G1-D2 approved; question on legal advice ("quel avis juridique jai pas ca moi ?"); decision to make the repository public immediately without legal advice ("Non on fais public direct, comme spotifast ils ont pas de prblm eux").

Done:

- **G1-D1 validated as written** — G1 dossier validated; ADRs 0001–0012 and 0015 moved to Accepted (ADR 0011 under G1-D1 and G1-D2; 0013 and 0014 were already Accepted under G1-D4 and G1-D3). Gate **G1 closed** (`docs/g1/report.md` §7).
- **G1-D2 approved** — MIT OR Apache-2.0 license and dependency allowlist (ADR 0011 accepted).
- **Repository visibility decided: public immediately, without prior legal advice** — the maintainer has no legal advice and chose "public direct", citing Spotifast. New **ADR 0016** (`docs/adr/0016-public-repository-without-prior-legal-advice.md`) records the dated accepted-risk decision with options, weighted scoring, opening conditions and re-examination conditions; it supersedes the "private until legal advice" clauses in the G0 report, project letter, compliance (Q-C6 and §8), threat model, ROADMAP, SPEC §6 and ADRs 0011, 0012, 0013 and 0015 without editing their technical decisions.
- **Legal advice explained** — a written opinion from a lawyer on the legal risk; not obtained and not required to proceed; it stays open as "not obtained" (`docs/compliance/deezer.md` §9).
- **Spotifast precedent checked against the research note** — Spotifast is a public MIT Rust Spotify client relying on librespot; public unofficial Deezer players exist (deezerd, dzr, open_deez_nuts, DeezPortal, sonora); precedent only, not a legal guarantee. Deezer's 2021 DMCA notice targeted download tools.
- **Opening conditions (ADR 0016)** — AGENT.md §8.4 open-source files (README, LICENSE-MIT, LICENSE-APACHE, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY), neutral public name (G0 D3), full-history secret scan, remote under the maintainer's GitHub account (`gh` CLI authenticated as `agecode-debug`; no remote configured yet). The repository was not opened in this session because the files and the name do not exist yet; the opening is M1 increment 4.
- **Documentation updated**: SPEC 0.2.1, ROADMAP 0.2.1 (G1 closed; M1 and M5 criteria updated; M1 plan awaiting validation), threat model, NFR budgets status, compliance §9, G0 report §8, project letter, G1 report §7, ADRs 0001–0016, CHANGELOG. No product code; no source files; no secret.
- **M1 plan written** (section above): six increments (toolchain and workspace, gates, open-source files, public opening, CI, traceability and bundle); **awaiting maintainer validation**. Required from the maintainer: neutral public name (D3), real contact channel for CODE_OF_CONDUCT and SECURITY, validation of the plan. D4 unchanged (local library in M3; OpenSubsonic optional later; Audius deferred).
- The public-repository decision changes M1 exit criterion 5 and adds the D3 name and contact inputs, so the plan is not auto-validated (AGENT.md §3.2).

### 2026-12-27 — Session 9 — M1 validated, public name Deezly, M1 execution

Maintainer answers: "M1 validé"; "Moi je préfer Deezly"; question on the contact channel ("Comment ca ? tu conseilel quoi ?").

Done:

- **D3 answered: public name "Deezly"** — new ADR 0017 records the dated maintainer decision and the accepted brand/trademark risk (Q-C3); it supersedes the neutral-name condition of ADR 0016 and the neutral-name wording of REQ-211. SPEC 0.2.2, compliance §10, G0 report §9 and G1 report §8 updated. Guardrails unchanged: prominent unofficial notice, no Deezer logo/icon/font, bundle id `app.deezly.music`.
- **M1 plan validated** on 2026-12-27 ("M1 validé"); execution started on branch `chore/m1-skeleton`; `main` was fast-forwarded to the G1 closure commit `dfb1a5e` before branching.
- **Contact channel recommended and defaulted**: `CODE_OF_CONDUCT.md` points to the maintainer's GitHub account `@agecode-debug`; `SECURITY.md` uses GitHub private vulnerability reporting (no e-mail address exposed; a dedicated e-mail alias is the alternative if the maintainer prefers). Replacement with an e-mail address is a one-line change.
- **M1 execution**: Rust 1.101.0 installed; 10-crate workspace skeleton with pinned toolchain, workspace lints (ADR 0012), `.cargo/config.toml` deployment target 15.0, `.config/nextest.toml`; open-source files (README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, LICENSE-MIT, LICENSE-APACHE); `deny.toml`, `.gitleaks.toml`; CI workflows (`ci.yml` on `macos-26`, `min-os.yml` on `macos-15`, `pr-title.yml`); `packaging/Info.plist`, `packaging/entitlements.plist`, `scripts/bundle.sh`; traceability table; verification record `docs/verification/m1-bundle-check.md`. No product feature code; no Deezer request; no secret.
- **Local verification**: build with Rust 1.101.0, fmt, Clippy `-D warnings`, nextest (0 tests, `--no-tests=pass`), doctests, `cargo doc -D warnings`, `cargo deny --locked check`, `gitleaks git` all pass; `scripts/bundle.sh` produces `dist/Deezly.app`, ad-hoc signed with Hardened Runtime and the four entitlements; `otool -l` shows minos 15.0. Details in `docs/verification/m1-bundle-check.md`.
- **Public opening and CI**: repository public at <https://github.com/agecode-debug/deezly>. It was created private so the first pull request could run CI before the open-source files reached `main`, then made public right after the merge, before any announcement (`visibility: PUBLIC` confirmed). PR [#1](https://github.com/agecode-debug/deezly/pull/1) "chore(m1): add workspace skeleton, CI and open-source files": `ci` and `pr-title` pass; merged by rebase (7 commits; `main` at `d729671`; branch deleted). PR [#2](https://github.com/agecode-debug/deezly/pull/2) "docs(m1): record public opening and CI verification": `ci` and `pr-title` pass; merged by rebase (`main` at `6067507`; branch deleted). CI runs: PR #1 <https://github.com/agecode-debug/deezly/actions/runs/52117571350>, PR #2 <https://github.com/agecode-debug/deezly/actions/runs/52117863057>, `main` at `d729671` <https://github.com/agecode-debug/deezly/actions/runs/52117679372>, `main` at `6067507` <https://github.com/agecode-debug/deezly/actions/runs/52118558790> — all success on `macos-26` (macOS 26.7.3, arm64). Branch protection on `main`: required checks `ci`, `pr-title` and `dco` (added in the close-out pass), pull request required (0 approvals), linear history, no force push, no deletions, enforced for administrators. Private vulnerability reporting enabled (`{"enabled":true}`). Topics: rust, macos, deezer, music, desktop-app; labels and milestones M2–M5 created. The `min-os` workflow was dispatched on `main` (run <https://github.com/agecode-debug/deezly/actions/runs/52120444631>) — success on `macos-15` (macOS 15.8.3, arm64; Rust 1.101.0; 0 tests).
- **M1 exit criteria**: (1) pinned toolchain + buildable workspace ✅; (2) `deny.toml` and `.gitleaks.toml` configured and passing locally and in CI ✅; (3) CI green on macOS arm64 ✅; (4) open-source files exist, contact channel GitHub `@agecode-debug`, changelog updated, README notice and risks, ADR 0016/0017 ✅; (5) pull-request workflow in use (PRs #1 and #2), `main` buildable after merge, public repository opened after a clean full-history secret scan ✅. **M1 is ready to close — maintainer ratification pending** (report: `docs/verification/m1-report.md`).
- **Close-out pass (2026-12-27, session 9)**: added `docs/verification/m1-report.md` (end-of-milestone report: exit criteria, deviations D1–D9, risks, decisions M1-R1 to M1-R4); replaced `pr-title.yml` with `pr-checks.yml` (`pr-title` + `dco` on every PR commit) and made `dco` a required check; added issue templates, pull-request template, labels (`area: domain|provider|audio|ui|tooling`, `compliance`) and milestones M2–M5; aligned `.config/nextest.toml` with ADR 0012 (`slow-timeout = "60s"`, no termination) and justified each Clippy allow in `Cargo.toml`; fixed stale neutral-name text in SPEC O4/N5, ROADMAP M5, compliance §6/§9/§10, G1 report R8 and G0 report §9; aligned the README notice with ADR 0017 verbatim; corrected STATE gate count, CODE_OF_CONDUCT leading line and the "working name" wording in `m1-bundle-check.md`. Recorded deviations: M1 commits on `main` are one-line subjects without bodies, REQ/ADR references or `Signed-off-by` (enforced from the next PR onward; rewriting history is decision M1-R2); CI check tools come from unpinned Homebrew installs (M1-R3); CI installs Rust through `rustup show` because no `dtolnay/rust-toolchain@1.101.0` tag exists; no build cache.

Next action: the maintainer answers M1-R1 to M1-R4 in `docs/verification/m1-report.md` (defaults: ratify M1; keep M1 commit history as recorded, enforce commit bodies, REQ/ADR references and DCO from the next PR onward; pin CI tools at M2; keep the GitHub contact channel). If M1 is ratified: write the M2 plan in `STATE.md` (domain core and provider contract in TDD, fake and second test provider, dependency-rule tests, removal of `--no-tests=pass`, CI tool pinning) for validation, then execute. D4 (secondary legal providers) can be answered at M3 at the latest.
