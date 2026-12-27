# G0 Decision Dossier — Trajectories and Recommendation

- Date: 2026-12-26
- Status: Proposed — waiting for G0 validation by the maintainer
- Requirements: AGENT.md §7.C, §12 item 5
- Evidence: `docs/compliance/deezer.md`, `docs/research/2026-12-26-deezer-api-status.md`, `docs/research/2026-12-26-legal-playback-sources.md`
- Addendum 2026-12-26: the maintainer clarified the goal (native Deezer client in Rust, like Spotifast). Decision D0 answered the same day: Option 2 — AGENT.md amended; trajectory E (unofficial Deezer client) adopted; recommendation D superseded. See §8.

## 1. Context

Verified on 2026-12-26:

- Deezer developer terms (updated 2026-10-27) reserve access to approved developers for private, non-commercial use; sound recordings are authorised only through the Deezer Widget; on-demand streaming applications, local copies, databases, AI use, reverse engineering, and DRM circumvention are forbidden.
- New Deezer developer registrations are closed (staff statements 2025-10-19 and 2026-11-30); the future of the developer platform and public API is under review (staff statement 2026-12-19). A January 2027 shutdown is claimed by third parties but not confirmed by Deezer.
- Full-track playback requires a written agreement with Deezer; the Native SDK is deprecated per Deezer's FAQ.
- 30-second previews via the API are described in Deezer guidelines and FAQ, but the binding Terms restrict all sound recordings to the widget: the capability is Uncertain until Deezer confirms it in writing.
- Legal alternatives exist: the user's own library (local files, self-hosted OpenSubsonic/Subsonic server, own Bandcamp purchases through its Subsonic beta) with no third-party compliance surface; Audius, whose Open Music License grants music players a streaming licence, with a free read plan (10 req/s, 500,000 req/month); Jamendo, full tracks under Creative Commons but non-commercial only; Internet Archive, per-item licensed but legally grey for consumer apps.
- The mission requires a native macOS client in Rust, provider-agnostic from the start, with no circumvention (AGENT.md R4).

## 2. Decision criteria and weights (defined before scoring)

Scores from 1 (worst) to 5 (best). The weighted total is an argument aid, not a measurement.

| Criterion | Weight | Meaning |
|---|---|---|
| C1 — Legal compliance and reversibility | 30% | Lowest legal risk; respects AGENT.md R4; easy to adapt if terms change. |
| C2 — Delivery feasibility without external dependency | 25% | Can the agent deliver it without a human partner, approval, or negotiation? |
| C3 — Value for an engineering showcase | 20% | Provider abstraction, real network integration, tests, compliance reasoning. |
| C4 — Utility for a real listener | 15% | Can a user play a meaningful amount of music? |
| C5 — Maintenance and scope cost | 10% | 5 = lowest effort and smallest surface; 1 = high effort or extra legal surface. |

## 3. Trajectories

### A — Deezer limited to authorised capabilities; playback from local library or fictitious provider

- **Content**: Deezer provider implements only authorised metadata access, usable only with the maintainer's approved developer account (registrations currently closed). Playback comes from the user's local library and a fictitious provider. No previews or Deezer playback until written confirmation.
- **Cost**: Low to medium. One metadata provider plus local library domain work. No dependence on a partner negotiation.
- **Risks**: Registrations are closed, so the Deezer part may stay disabled indefinitely; without a streaming provider the product serves local-library users only; the "Deezer client" positioning is weak.
- **Showcase value**: Medium. Strong compliance reasoning and provider abstraction; weak real streaming demonstration.
- **Evidence**: compliance analysis §3; research notes on Deezer.

### B — Deezer playback under a partner agreement (obtained or not)

- **Content**: The maintainer requests a Deezer partnership for full playback; the product targets the official partner route (written agreement, likely commercial terms, Deezer-controlled player surface). If the agreement is not obtained, the project falls back to A or C.
- **Cost**: High and outside the agent's control: business development, legal review, possible commercial conditions, Deezer SDK integration terms. Open-source publishing of a client holding partner credentials needs its own legal review.
- **Risks**: Agreement may never come; commercial conditions may conflict with open-source showcase goals; Deezer may change or withdraw access (§VIII); timeline unknown.
- **Showcase value**: High if granted: a true native Deezer desktop client with full playback. Low if not granted.
- **Evidence**: Deezer FAQ (partnership form, commercial agreement, no paid API); Terms §III.

### C — Another legal provider as first playback source; Deezer as optional metadata

- **Content**: The product's first real playback source is legal: local library, OpenSubsonic/Subsonic, and one openly licensed streaming provider (Audius preferred; Jamendo only under non-commercial posture). Deezer provider exists only for authorised metadata, usable only with an approved account.
- **Cost**: Medium: two provider implementations (local and streaming) plus protocol/compliance verification. No approval from Deezer needed for playback.
- **Risks**: Catalogue coverage of an openly licensed provider is narrower than a major service; terms are revocable (Audius API Terms) or dated (Jamendo 2013, non-commercial only); product identity must stay honest and not pretend to be a Deezer client.
- **Showcase value**: High: demonstrates two real providers through one contract, real network resilience, and compliance-driven capability declarations.
- **Evidence**: legal playback sources research; provider terms.

### D — Layered hybrid (recommended): legal sources first, Deezer as a gated optional provider

- **Content**: Trajectory C as the base, with trajectory A's Deezer provider as an optional module:
  1. Local library and OpenSubsonic/Subsonic as always-legal, zero-compliance-surface sources (M2–M3).
  2. Audius as the first third-party streaming provider, after G1 legal and technical verification (M3); Jamendo only as an optional non-commercial provider; Internet Archive excluded from v1.
  3. Deezer provider limited to capabilities classified Authorized and documented in `docs/compliance/deezer.md`, enabled only when the user supplies an approved developer account. Previews and full playback remain unimplemented until written confirmation or partner agreement.
  4. Partner agreement (B) treated as an optional upside, not a dependency. If obtained, a new ADR enables Deezer playback.
- **Cost**: Medium; same provider work as C plus a small metadata-only Deezer module (which is also the vehicle for the capability-model showcase).
- **Risks**: Same as C; plus the Deezer module must be kept strictly gated and re-verified when Terms change. Branding risk handled by renaming before public announcement.
- **Showcase value**: Highest: local/self-hosted playback, real streaming provider, provider-agnostic contract proof, and a compliance-gated Deezer module.
- **Evidence**: combines the evidence of A and C.

## 4. Scoring

| Criterion (weight) | A | B | C | D |
|---|---|---|---|---|
| C1 Legal compliance and reversibility (30%) | 5 | 2 | 4 | 5 |
| C2 Feasibility without external dependency (25%) | 2 | 1 | 3 | 4 |
| C3 Engineering showcase (20%) | 3 | 4 | 4 | 5 |
| C4 Utility for a listener (15%) | 1 | 2 | 4 | 4 |
| C5 Maintenance and scope cost (10%) | 3 | 2 | 3 | 3 |
| **Weighted total** | **3.05** | **2.15** | **3.65** | **4.40** |

Scoring rationale: A loses on feasibility because app registrations are closed and on utility because it cannot play a catalogue. B can reach utility 5 and showcase 5 if an agreement is granted, but its expected feasibility and legal clarity are low; a granted agreement triggers re-examination. C is compliant and feasible; it loses showcase points only against D's gated Deezer module. D keeps C's qualities and adds the capability-model demonstration.

## 5. Recommendation

Adopt **Option D (layered hybrid)**.

Justification: it keeps Deezly fully legal and deliverable without an external approval, gives a real streaming demonstration through a documented licence (Audius, subject to G1 verification), keeps the multi-provider architecture as the centre of the showcase, and preserves a clean path to Deezer if the maintainer obtains an approved account or a partner agreement. No option silently reduces compliance.

## 6. Re-examination conditions

- Deezer grants a written partner agreement: open an ADR to add full playback through the agreed channel (Option B becomes attractive).
- Deezer reopens registrations and confirms previews (or widget integration) in writing: re-verify `docs/compliance/deezer.md` and enable the confirmed capability in the Deezer provider.
- Deezer announces an API or portal shutdown or changes its Terms: update the compliance analysis the same session and disable affected capabilities.
- Audius terms or catalogue change materially, or G1 verification finds a blocker: replace the third-party provider (Jamendo if the project confirms a non-commercial posture, or another source with documented terms).
- Maintainer decides to pursue a Deezer partnership as the main objective: re-run this decision with B weighted by the agreement status.
- Legal review of the product name concludes a trademark risk: rename before public announcement.

## 7. Consequences

- **Positive**: product useful from M3 with local and self-hosted music; real streaming integration with documented terms; Deezer path stays open and compliant; no dependency on Deezer approval.
- **Negative**: no Deezer full playback unless a written agreement is obtained; third-party catalogue narrower than Deezer's; extra compliance work per provider.
- **Accepted debt**: Deezer provider may stay unused for a long time and must be maintained behind a gate; Audius catalogue flakiness handled at the provider boundary.

## 8. Addendum 2026-12-26 — decision D0: trajectory E (unofficial Deezer client) adopted

### Decision record

On 2026-12-26 the maintainer clarified the goal (remake the Deezer app in Rust, like Spotifast for Spotify), then answered decision D0 with Option 2: amend AGENT.md and build an unofficial Deezer client under guardrails. AGENT.md §1, R4, and §7.C were amended the same day. Details and guardrails: `docs/g0/goal-clarification.md`; prior art: `docs/research/2026-12-26-native-clients-prior-art.md`.

### Trajectory E — unofficial Deezer client (adopted)

- **Content**: native Rust macOS client. Primary provider: Deezer, through the public API where it works (catalogue metadata, search) and Deezer's undocumented web-player interface for the listener's own account (session cookie in Keychain, encrypted stream URLs, in-memory decryption, account playlists and favourites, listen reporting). Secondary providers: local library and OpenSubsonic/Subsonic through the same provider contract, as fallback. Guardrails are specified as REQ-206 to REQ-211 in `SPEC.md`.
- **Cost**: medium to high. Private interface mapping, session sign-in flow, key retrieval and stream decryption, audio pipeline hand-off, fake-server fixtures for tests, ongoing maintenance when Deezer changes its interface. G1 prototypes and ADR 0015 size the work before M3.
- **Risks**: outside Deezer developer terms, and in Deezer's reading outside its consumer terms (reverse engineering, protective measures, on-demand streaming); account suspension risk; legal status of stream decryption unsettled; takedown or legal request risk for a public repository (the 2021 DMCA notice targeted download tools, not streaming-only players); undocumented endpoints can break at any time. Mitigations: guardrails of REQ-206 to REQ-211, dated compliance record, legal advice and private repository before public release, isolated provider layer, legal fallback providers.
- **Showcase value**: high. Real streaming client in Rust: session handling, decryption and audio pipeline, private interface isolated behind a provider contract with contract tests and fault injection, native macOS integration, explicit risk documentation.
- **Utility for a listener**: high for Deezer subscribers.
- **Evidence**: prior-art research note; `docs/compliance/deezer.md` §3.1 and §6; decision D0 record in `docs/g0/goal-clarification.md` §8.

### Scoring note

The scores in §4 were defined while AGENT.md R4 forbade private interfaces; they weight legal compliance (C1, 30%) under that rule and are not valid for comparing E with D. With R4 amended, E is the only trajectory that meets the stated goal; D's legal sources are retained as secondary providers within E.

### Conditions of re-examination

- Deezer blocks, breaks, or removes the undocumented interface, or its terms change: update `docs/compliance/deezer.md` the same session, adapt or disable the Deezer provider, fall back to local/OpenSubsonic.
- Legal advice concludes that a public repository is too exposed: keep the repository private, narrow the guardrails, or reconsider the trajectory with the maintainer.
- Deezer grants a written partner agreement: open an ADR to evaluate the official route for playback.
- Maintenance cost of the private interface exceeds the plan across two milestones: re-evaluate with the maintainer.

### Consequences

- **Positive**: the stated goal is met (full Deezer playback in a native Rust client); multi-provider architecture and legal fallbacks are kept.
- **Negative**: accepted legal and account risk; public showcase needs a careful disclaimer; no Deezer partner support; dependencies on undocumented behaviour.
- **Accepted debt**: fixture and mock maintenance for the private interface; legal review pending before public release.

### Update (2026-12-27)

The maintainer decided to make the repository public without prior legal advice; this supersedes the conditions in this section that require legal advice and a private repository before public release (ADR 0016; `docs/g0/report.md` §8).
