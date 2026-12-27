# STATE.md — Deezly

- Last updated: 2026-12-27 (session 4)
- Current phase: Phase 0 — G0 gate. Decision D0 answered (Option 2: amend AGENT.md; unofficial Deezer client under guardrails). AGENT.md amended and Phase 0 deliverables revised; submitted for G0 validation.
- Session opening note (session 1): `STATE.md`, `SPEC.md`, and ADRs did not exist at session start; the folder contained only `AGENT.md`. The session opened Phase 0 (§12).

## Gate status

| Gate | Status | Date | Reference |
|---|---|---|---|
| G0 — Scope and compliance | Revised deliverables submitted for maintainer validation | 2026-12-26 | `docs/g0/report.md` (revised), `docs/g0/goal-clarification.md` |
| G1 — Architecture | Not started | — | Planned in `docs/g0/report.md` §5 (ADRs 0001–0015) |

## Session log

### 2026-12-26 — Session 1 — Phase 0 (G0)

Done:

- Read `AGENT.md`; checked environment: macOS 27.2.1, rustc and cargo present, git installed; working folder is not a git repository.
- Verified Deezer primary sources on 2026-12-26: Terms of use (last updated 2026-10-27), developer guidelines, logo guidelines, developer FAQ (updated 2025-05-14), Community Manager reply of 2026-12-19. Researched staff statements of 2025-10-19 and 2026-11-30, community and secondary claims, and legal playback alternatives.
- Wrote research notes: `docs/research/2026-12-26-deezer-api-status.md`, `docs/research/2026-12-26-legal-playback-sources.md`.
- Wrote compliance analysis: `docs/compliance/deezer.md` (dated, sourced, each capability classified; unverified points marked).
- Wrote G0 deliverables: `docs/g0/project-letter.md`, `SPEC.md` 0.1, `docs/g0/decision.md`, `ROADMAP.md`, `docs/g0/report.md` (includes G0 decisions and Phase 1 ADR plan).
- Created repository structure: `docs/adr/`, `docs/research/`, `docs/compliance/`, `docs/security/`, `docs/verification/`, `docs/g0/`; created `CHANGELOG.md` (Keep a Changelog, Unreleased entry for Phase 0) as required in M0 (AGENT.md §4).
- Audit pass in the same session: added the Deezer audio-quality classification, aligned capability-matrix cells with recorded sources (Jamendo moved out of the v0.1 matrix), fixed NFR-004 coverage in `ROADMAP.md`, reworded two report statements, translated one heading.
- No product code written (G0 gate).

Key verified facts:

- Deezer terms (2026-10-27): approved developers only, private non-commercial use, sound recordings only through the Deezer Widget, no on-demand streaming, no local copies or Content database, no reverse engineering or DRM circumvention.
- Deezer new application registrations closed (staff, 2026-11-30; disabled for individuals since 2025-10-19); developer platform and public API "under review" (staff, 2026-12-19). Claimed January 2027 shutdown not confirmed by any Deezer source.
- 30-second API previews conflict with Terms §III.3: classified Uncertain; full playback forbidden without written agreement.
- Legal playback options: local files and self-hosted OpenSubsonic/Subsonic; Audius; Jamendo (non-commercial only); Internet Archive (legally grey, excluded from v1).

Decisions taken by the agent inside the G0 mandate (not structural, revocable):

- Deliverable paths: gate documents under `docs/g0/`; research notes under `docs/research/` dated 2026-12-26; empty directories kept with `.gitkeep`.
- All repository content written in English (AGENT.md R11).

### 2026-12-26 — Session 2 — Goal clarification and conflict signal

Maintainer input (2026-12-26): « Le but c'était de refaire l'papli deezer en rust hein, comme spotifast par exemple » — the goal is a native Deezer client in Rust, like Spotifast for Spotify, not a provider-agnostic client with legal sources first.

Done:

- Researched Spotifast (native Rust Spotify client, egui, MIT; listener's own Spotify app Client ID for the Web API + librespot for playback with Premium; Keychain; no telemetry; unofficial) and existing unofficial Deezer players in Rust and other languages (dzr, deezerd, open_deez_nuts, DeezPortal, sonora): all use Deezer's undocumented web-player interface with the listener's ARL session, encrypted media URLs, and in-memory stream decryption; Deezer's 2021-02-10 GitHub DMCA notice targeted Deezer download tools.
- Wrote `docs/research/2026-12-26-native-clients-prior-art.md` and `docs/g0/goal-clarification.md` (problem, options, recommendation, guardrails, proposed AGENT.md amendment, impact).
- Added dated addenda to `docs/g0/report.md`, `docs/g0/decision.md`, `docs/g0/project-letter.md`, `SPEC.md`, `ROADMAP.md`; updated `CHANGELOG.md`.
- Conflict signaled per AGENT.md §11/R12; `AGENT.md` not modified at that point; no product code.

### 2026-12-26 — Session 3 — Decision D0 and G0 revision

Maintainer answer to D0 (2026-12-26, written through the decision prompt): **Option 2** — amend AGENT.md; build the unofficial Deezer client under guardrails.

Done:

- Amended `AGENT.md` with dated note: §1 mission (unofficial client), R4 (Deezer exception and guardrails), §7.C last bullet. Maintainer approval recorded in `docs/g0/goal-clarification.md` §8.
- Revised Phase 0 deliverables:
  - `SPEC.md` 0.1.1: objectives, non-objectives, glossary, use cases, REQ-203, REQ-205, REQ-206 revised; REQ-207 to REQ-211 added; REQ-502 revised; capability matrix and compliance section updated. 48 REQ, 12 NFR.
  - `ROADMAP.md` 0.1.1: M3 is the Deezer provider first with the local library as secondary; M5 adds unofficial notice, neutral name, private repository until legal advice.
  - `docs/compliance/deezer.md`: §3.1 accepted-risk classifications, §6 rules revision, Q-C6 legal review; classifications stay Forbidden by Deezer terms.
  - `docs/g0/project-letter.md`: rewritten for the unofficial Deezer client goal.
  - `docs/g0/decision.md` §8: trajectory E adopted, costs, risks, showcase value, re-examination conditions, scoring caveat.
  - `docs/g0/report.md`: revised summary, decisions (D0 answered; D1–D5), evidence, risks, ADR plan (ADR 0015 added), next action.
  - `docs/g0/goal-clarification.md`: status set to Decided; §8 decision record.
  - `CHANGELOG.md`: revision entry.
- No product code written (G0 and G1 not validated).

Guardrails recorded (binding in SPEC REQ-206 to REQ-211): ARL session in Keychain only; no secret or decryption key in the repo (CI secret scan); decryption key obtained at runtime from Deezer's web player; audio in memory only, no download or export; listen reports sent to Deezer; conservative rate limiting; paid accounts only and subscription entitlement; minimalist private interface surface; prominent "unofficial, not affiliated with Deezer" notice; neutral public name.

Decisions requested from the maintainer:

1. **D1** — Validate revised G0 and trajectory E. Default: validate.
2. **D2** — Paid Deezer test account for dated manual checks only (never committed or logged). Default: maintainer provides one for M3 manual check.
3. **D3** — Neutral public name before any public announcement; "Deezly" stays a working name. Default: yes.
4. **D4** — Secondary legal providers: local library in M3, OpenSubsonic optional later, Audius deferred. Default: as stated.
5. **D5** — Initialise git at G0 validation, commit Phase 0 on a branch with a Conventional Commit, keep the repository private until legal advice. Default: yes.

Open questions and blockers:

- G0 validation pending. No product code before G0 and G1 validations.
- Working folder is not a git repository (D5).
- Legal advice recommended before any public release; repository private until then.
- Not verified: January 2027 shutdown claim, `/myapps` banner, full OAuth scope list, numeric quotas, partner SDK details, Deezer action against streaming-only third-party players, Deezer consumer terms article numbers quoted by prior art, current state of undocumented Deezer endpoints (no live test performed), licences of sonora and DeezPortal.

Next action: maintainer validates revised G0 and answers D1–D5. After G0 validation, open Phase 1 (G1): ADRs 0001–0015 as "Proposed" (including ADR 0015 unofficial Deezer provider), budgets and measurement protocol, `SPEC.md` 0.2, `docs/security/threat-model.md`, isolated prototypes for the undocumented interface with the maintainer's own account only. No product code before G1 validation.

### 2026-12-27 — Session 4 — Project relocation and handoff prompt

Done:

- Project folder moved from the Freebuff local-project folder (`~/.config/freebuff-desktop/local-projects/34d17966-deaf-4c60-bb05-25b38ae9b756`) to `/Users/sacha/dev/perso/deezly`. The Freebuff entry is now a symlink to the new folder; do not delete it. If the folder is moved again, reopen the project in Freebuff, otherwise workspace tools fail with "Open the enrolled project first".
- Added `RESUME_PROMPT.md` (root): handoff prompt for a new assistant session (context, decisions, next action, rules, practical notes). It is a convenience aid; `STATE.md` remains the authoritative resume point.
- No deliverable content changed; no product code; no decision changed. Gate status and next action are unchanged.
