# G0 Gate Report — Phase 0 (revised)

- Date: 2026-12-26 (first issue; revised the same day after decision D0); addendum §7 added 2026-12-27
- Phase: Phase 0 — gate G0 (scope and compliance), AGENT.md §12
- Status: Closed — validated by maintainer decision D1 on 2026-12-27 (§7 addendum). No product code was written for G0. Phase 1 started after G0 validation.

## 1. Summary (five lines)

1. The maintainer clarified the goal on 2026-12-26: remake the Deezer desktop app in Rust, like Spotifast for Spotify. Decision D0 was answered the same day with Option 2: amend AGENT.md and build an unofficial Deezer client under guardrails.
2. AGENT.md §1, R4, and §7.C were amended with a dated note; guardrails are specified as REQ-206 to REQ-211 in SPEC 0.1.1 (Keychain-only session, no secret or key in the repo, runtime key retrieval, in-memory audio, no download or export, listen reports, rate limiting, paid accounts only, unofficial notice, neutral name).
3. Deezer facts are unchanged: developer terms (2026-10-27) forbid recordings outside the widget, on-demand streaming, reverse engineering, and DRM circumvention; registrations are closed (2026-11-30); the platform is "under review" (2026-12-19); full playback is partner-only. The undocumented interface is classified Forbidden by Deezer terms and accepted as a documented risk by dated maintenance decision.
4. Phase 0 deliverables were revised: project letter, SPEC 0.1.1 (48 REQs), ROADMAP 0.1.1 (Deezer provider first in M3, local library secondary), compliance analysis (§3.1, §6), decision dossier (trajectory E adopted), ADR plan (ADR 0015 added), STATE.
5. Next: the maintainer validates revised G0 and answers D1–D5; then Phase 1 (G1) produces ADRs 0001–0015, budgets, SPEC 0.2, threat model, and required prototypes. No product code before G1 validation. Keep the repository private and seek legal advice before any public release (superseded by §8 and ADR 0016: repository public without prior legal advice).

## 2. Decisions requested from the maintainer

Decision D0 was answered on 2026-12-26 (Option 2, recorded in `docs/g0/goal-clarification.md` §8). Remaining decisions:

| # | Decision | Options | Default recommendation |
|---|---|---|---|
| D0 | Clarified goal: may AGENT.md be amended to allow an unofficial Deezer client? | 1) Keep AGENT.md; 2) Amend AGENT.md; 3) Official partner route only | **Answered: Option 2** — AGENT.md amended; trajectory E adopted |
| D1 | Validate the revised G0 deliverables and trajectory E | Validate as written / amend | Validate G0 and adopt trajectory E (`docs/g0/decision.md` §8) |
| D2 | Deezer test account for manual checks | (a) maintainer uses their own paid Deezer account for dated manual checks only, never committed or logged; (b) no account available, Deezer manual checks stay unchecked | **(a)**; required for the M3 manual check |
| D3 | Product name and branding | (a) neutral public name chosen before any public announcement, "Deezly" as working name only; (b) other | **(a)**; avoids implied affiliation |
| D4 | Secondary legal providers | Local library (M3), OpenSubsonic/Subsonic (optional), Audius (deferred) | **local library in M3**, OpenSubsonic optional in M4+, Audius deferred |
| D5 | Repository setup and visibility | (a) initialise git at G0 validation, commit on a branch with a Conventional Commit, keep the repository private until legal advice (visibility part superseded by §8 and ADR 0016); (b) other | **(a)**; the folder is not a git repository today |

## 3. Evidence — deliverables and verification status

| Deliverable (AGENT.md §12) | Path | Status |
|---|---|---|
| 1. Project letter | `docs/g0/project-letter.md` | Revised 2026-12-26 after D0 |
| 2. STATE.md, CHANGELOG.md and minimal structure | `STATE.md`, `CHANGELOG.md`, `docs/adr/`, `docs/research/`, `docs/compliance/`, `docs/security/`, `docs/verification/` | Updated 2026-12-26 |
| 3. Deezer compliance analysis | `docs/compliance/deezer.md` | Revised 2026-12-26: §3.1 accepted-risk classifications, §6 rules revision |
| 4. SPEC | `SPEC.md` | Version 0.1.1, 2026-12-26: 48 functional requirements, capability matrix, 12 initial NFRs |
| 5. G0 decision dossier | `docs/g0/decision.md` | §8 added 2026-12-26: trajectory E adopted, risks, re-examination conditions |
| 6. ROADMAP M0–M5 | `ROADMAP.md` | Version 0.1.1, 2026-12-26: M3 Deezer first, local library secondary |
| 7. Phase 1 ADR list and questions | §2 and §5 of this report | Updated 2026-12-26 (ADR 0015 added) |
| 8. Goal clarification and decision record | `docs/g0/goal-clarification.md` | Decided 2026-12-26: Option 2; §8 records applied actions |
| Research notes (AGENT.md §4) | `docs/research/2026-12-26-deezer-api-status.md`, `docs/research/2026-12-26-legal-playback-sources.md`, `docs/research/2026-12-26-native-clients-prior-art.md` | Written 2026-12-26 |

### Verification record (what was checked and how)

- **Verified directly on primary Deezer pages (2026-12-26)**: Terms of use (27 October 2026) read in full; developer guidelines; logo guidelines; developer FAQ (updated 2025-05-14); Deezer Community Manager reply of 2026-12-19.
- **Verified through web research with source URLs (2026-12-26)**: Deezer staff statements of 2025-10-19 and 2026-11-30 (secondary extraction, pages not opened directly); secondary claims in kellnerd/harmony#299; legal source terms for local files, OpenSubsonic/Subsonic, Audius, Jamendo, Internet Archive, MusicBrainz, Cover Art Archive, ListenBrainz, Last.fm.
- **Verified for the goal clarification (2026-12-26)**: Spotifast documentation (How It Connects, What Spotify Lets a Client Do, What is Spotifast); deezerd 0.2.0 documentation; open_deez_nuts ADR 0002; dzr and DeezPortal READMEs; sonora source comments; GitHub DMCA notice 2021-02-10-deezer read directly.
- **Not verified, explicitly marked in the documents**: January 2027 shutdown date; `/myapps` banner; `/api`, `/api/oauth`, `/api/permissions` content (login-gated); full OAuth scope list; PKCE support; numeric rate limits; partner SDK details; Jamendo stream behaviour for `audiodownload_allowed=false`; Bandcamp Subsonic terms; OpenSubsonic specification licence; Internet Archive consumer-use permission; lofty 0.26 and Symphonia version and licence details; any Deezer action against streaming-only third-party players; the current behaviour of Deezer's undocumented endpoints (no live test performed); Deezer consumer terms article numbers quoted by prior art; licences of sonora and DeezPortal.
- **No product code** was written and no build or test applies at G0. Documents were checked for required paths and section completeness; the consistency check confirms 48 REQ-xxx and 12 NFR-xxx in `SPEC.md`, each cited in `ROADMAP.md`. `AGENT.md` was modified only after the maintainer's written decision D0.

## 4. Risks and open questions

- **R1 — Legal and account risk of the unofficial provider**: outside Deezer developer terms (and consumer terms in Deezer's reading); account suspension possible; legal status of stream decryption unsettled; a public repository could attract legal requests or takedowns beyond suspension (Deezer's 2021 DMCA notice targeted download tools). Mitigation: guardrails REQ-206 to REQ-211, repository private until legal advice, dated decision and disclaimer, legal fallback providers (repository-visibility mitigation superseded by §8 and ADR 0016).
- **R2 — Undocumented interface fragility**: Deezer can change or block endpoints at any time. Mitigation: isolated provider layer, mock/fixture tests, fallback to local library and OpenSubsonic.
- **R3 — Deezer official API status**: registrations closed, future under review, January 2027 shutdown unconfirmed. The unofficial route does not depend on the developer portal registration, but public API availability for catalogue data may change; the provider falls back to the account gateway or declares the capability unsupported.
- **R4 — Identity and branding**: neutral public name before any public announcement; prominent "unofficial, not affiliated with Deezer" notice; no Deezer logo misuse.
- **R5 — Public showcase framing**: a reader may judge the project by its choice to use an undocumented interface. The repository must state the decision, guardrails, and risks plainly; M5 requires legal advice obtained or public release deferred (superseded by §8 and ADR 0016).
- **R6 — Repository**: the folder is not a git repository; history is part of the showcase (AGENT.md §8.3) and of the dated-decision trail. Mitigation: D5 (private repository at first; superseded by §8 and ADR 0016).
- **Open questions to resolve at G1 (prototypes allowed if isolated)**: actual request/response shapes of the undocumented interface (with the maintainer's own paid account, not in CI); ARL sign-in flow and expiry handling; decryption key retrieval method and fingerprint check; listen reporting call; rate limits; audio quality options per plan; Mix/Flow; lyrics; whether free accounts can browse metadata.

## 5. Phase 1 (G1) ADR plan — not yet written

All ADRs below will be created with status "Proposed" in Phase 1, each with weighted criteria, at least two credible options plus the minimal option, dated sources, and consequences (AGENT.md §6.1). No product code before G1 validation.

| ADR | Working title | AGENT.md §6.2 topic | Inputs and research needed |
|---|---|---|---|
| 0001 | Rust version and MSRV policy | Toolchain, MSRV | Current stable version from official Rust sources; pinned toolchain file; MSRV policy. |
| 0002 | Workspace structure and crate boundaries | Workspace and crates | Domain / providers / audio / persistence / interface boundaries; dependency rule; no provider in UI; proof by a second provider (REQ-102, REQ-103). |
| 0003 | Async runtime and concurrency model | Runtime and concurrency | Runtime vs threads and channels; cancellation, backpressure; pipeline constraints (REQ-303, REQ-305, NFR-008). |
| 0004 | Interface stack and Rust-core bridge | UI stack and bridge | AppKit/SwiftUI with bridge vs Rust UI framework vs WebView; weighted criteria from AGENT.md §7.D; bridge ownership, errors, ABI. |
| 0005 | Audio engine, decoding and output | Audio engine | macOS audio APIs (documentation Apple and SDK headers); in-memory decryption and decoding pipeline; buffer, prefetch, backpressure, cancel; candidate libraries verified. |
| 0006 | Provider contract and capability model | Provider contract and capabilities | Fixed capability set, normalised errors, pagination, rate budget, contract test suite, capability matrix consolidation for SPEC 0.2. |
| 0007 | Authentication and credential storage | Authentication and credentials | Keychain abstraction; Deezer ARL session and web sign-in (REQ-205, REQ-601); public-client flows (PKCE) for other providers only; refresh and logout (REQ-604). |
| 0008 | Cache policy per provider | Cache | No audio on disk (REQ-209, REQ-502); metadata cache bounds, eviction, corruption, privacy, purge; Deezer constraints from compliance analysis. |
| 0009 | Local storage and format | Local storage | Library index, playlists, settings, migrations, corrupt-store recovery (REQ-501, REQ-503). |
| 0010 | Telemetry and diagnostics | Telemetry | Default none; opt-in diagnostics; logging policy and redaction (REQ-602, REQ-603). |
| 0011 | Project license and dependency license policy | Licence | License options compatible with Rust ecosystem and Apple distribution; dependency allowlist; third-party notices. |
| 0012 | Testing, benchmarking and CI strategy | Tests, benchmarks, CI | Test pyramid, contract tests, fixtures, fault injection, property tests, secret scan, runners on macOS arm64, benchmark methodology (AGENT.md §8.2, §8.3). |
| 0013 | Packaging, signing, notarization and updates | Packaging and distribution | Sandbox and entitlements, signing, notarization, update mechanism or explicit absence (AGENT.md §7.E). |
| 0014 | Minimum macOS version and target architectures | macOS version and architectures | Apple Silicon first; Intel only if justified; minimum macOS version justified by APIs and data. |
| 0015 | Unofficial Deezer provider under guardrails | Provider exception (AGENT.md R4, §7.C) | Minimal private surface (REQ-207); ARL sign-in and expiry; runtime key retrieval and fingerprint; in-memory stream decryption; listen reporting; rate limit; entitlement checks; mock server and fixtures; disclaimer and neutral name; legal notice. |

Also planned in Phase 1 (not ADRs): quantified NFR budgets and measurement protocol in `docs/verification/`; `docs/security/threat-model.md`; `SPEC.md` 0.2 with consolidated capability matrix and target architecture; results of any isolated prototype written in `docs/research/`.

## 6. Next action

The maintainer reviews this revised report, answers D1–D5, and validates G0. After G0 validation, the agent opens Phase 1 (G1) under the same rule: no product code until G1 is validated. `STATE.md` records the gate status and the next action.

## 7. Addendum — G0 validation (2026-12-27)

Maintainer decision of 2026-12-27: **D1 answered — validate G0 and trajectory E** (revised deliverables as written, `docs/g0/decision.md` §8). Gate G0 is closed.

- **D5 executed** on 2026-12-27: `git init -b main`, local identity `Sacha <99119244+agecode-debug@users.noreply.github.com>`, branch `docs/phase-0-g0`, commit `0fc25b8` (`docs(g0): add phase 0 deliverables and gate report`, 17 files, `.gitignore` included); `main` and `docs/phase-0-g0` point to the same commit. The identity and commit hash were updated by the history rewrites recorded in `STATE.md` (sessions 6 and 10). No remote is configured; the repository stays local and private until legal advice (superseded by §8: public without prior legal advice, ADR 0016).
- **D2** (paid Deezer account for the M3 manual check): still to be provided by the maintainer at M3; never committed or logged.
- **D3** (neutral public name before any public announcement) and **D4** (secondary legal providers: local library in M3, OpenSubsonic optional later, Audius deferred): carried unchanged into G1 as open items; not re-decided at G0 (D3 answered in §9: Deezly kept, ADR 0017).
- Phase 1 (G1) opened on branch `docs/phase-1-g1`; its dossier is `docs/g1/report.md`. No product code was written.

## 8. Addendum — repository visibility (2026-12-27)

- On 2026-12-27 the maintainer answered the repository-visibility question raised in `docs/g1/report.md` §6: they have no legal advice and decided to make the repository public immediately, without prior legal advice (`STATE.md` session 8).
- ADR 0016 (`docs/adr/0016-public-repository-without-prior-legal-advice.md`) records this dated accepted-risk decision and supersedes the "repository private until legal advice" mitigation in R1, the M5 "legal advice obtained or public release deferred" condition in R5, and the related statements in this report, the project letter, the compliance analysis (Q-C6, §8), the threat model, ROADMAP, SPEC §6 and ADRs 0011, 0012, 0013 and 0015. The risk itself is unchanged and remains accepted.
- Opening conditions (AGENT.md §8.4 open-source files, neutral public name from D3, full-history secret scan) are in ADR 0016 and the M1 plan in `STATE.md`.

## 9. Addendum — public product name (2026-12-27)

- **D3 answered**: the maintainer chose to keep "Deezly" as the public product name ("Moi je préfer Deezly"), after being informed that the name is derived from "Deezer" and that this accepts a brand and trademark risk (Q-C3). ADR 0017 (`docs/adr/0017-public-product-name-deezly.md`) records the decision and its guardrails. The earlier plan of a neutral public name before any public announcement is superseded for the name only; the unofficial, non-affiliated notice and the avoidance of Deezer logos remain required.
- This decision supersedes every earlier "neutral public name before public announcement" wording in G0 deliverables (project letter, goal clarification, this report).
- **D4** (secondary legal providers) is still open (default: local library in M3, OpenSubsonic optional later, Audius deferred).
