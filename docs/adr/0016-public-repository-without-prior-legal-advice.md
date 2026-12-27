# ADR 0016 — Public Repository Without Prior Legal Advice

- Status: Accepted (maintainer decision, 2026-12-27)
- Date: 2026-12-27
- Related: AGENT.md §1, §8.4, R4, R7, R12; SPEC REQ-211; ROADMAP M1 criterion 5, M5 criterion 7; ADR 0011, ADR 0012, ADR 0013, ADR 0015; `docs/g0/report.md` §4 R1, R5; `docs/compliance/deezer.md` Q-C6
- Evidence: `docs/research/2026-12-26-native-clients-prior-art.md`; `docs/research/2026-12-27-platform-distribution-ci.md` §3; `docs/g1/report.md` §6–§7; `STATE.md` sessions 7–8

## Context and constraints

- G0 and G1 recommended legal advice before any public release and keeping the repository private until then (`docs/g0/report.md` §4 R1 and R5, `docs/compliance/deezer.md` Q-C6). Legal advice means a written opinion from a lawyer who reviews the project and Deezer's terms; it is recommended risk mitigation, not an approval the maintainer must already hold.
- Deezer's 2021-02-10 DMCA notice targeted download tools and invoked circumvention of effective technological measures. Research found no action against a streaming-only Deezer player (not verified as proof that none exists) (`docs/research/2026-12-26-native-clients-prior-art.md`).
- The private-until-legal-advice condition is written in several governance documents: G0 report R1 and R5, `docs/g0/decision.md` §8, `docs/g0/goal-clarification.md` §3–§4, `docs/g0/project-letter.md`, Q-C6 in `docs/compliance/deezer.md`, threat model TM-03 and residual risks, ROADMAP M1 criterion 5 and M5 criterion 7, SPEC §6 constraints, and ADRs 0011, 0012, 0013 and 0015.
- AGENT.md §1 describes the repository as a public engineering showcase. AGENT.md §8.4 requires README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY and LICENSE before any public announcement. REQ-211 and G0 decision D3 require a neutral public product name before public release.
- On 2026-12-27 the maintainer stated that they have no legal advice and decided to make the repository public immediately ("Non on fais public direct, comme spotifast ils ont pas de prblm eux"). The maintainer also approved the project license (G1-D2, ADR 0011).
- Spotifast, the cited example, is a public MIT-licensed Rust Spotify client; its playback relies on librespot, a mature open-source Spotify client library. Deezer has no equivalent library; existing public Deezer players implement the undocumented interface and decryption themselves (deezerd, dzr, open_deez_nuts, DeezPortal, sonora). Public prior art shows that public unofficial streaming clients exist; it does not remove the legal risk.
- GitHub-hosted standard runners are free for public repositories (`docs/research/2026-12-27-platform-distribution-ci.md` §3).
- On 2026-12-27 the repository has no remote configured; the `gh` CLI on the reference machine is authenticated as GitHub account `agecode-debug`.

## Questions

1. Should the repository stay private until a legal opinion is obtained, or become public now?
2. Which conditions apply before the repository is opened publicly?
3. Which earlier clauses does this decision replace?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Private until legal advice** | Stay private; open after a lawyer's written opinion | Lowest exposure; keeps Q-C6 as written | Depends on a lawyer (cost, delay); no public showcase until then; the maintainer has no legal advice |
| **B. Public now, no prior legal advice** (chosen) | Open the repository publicly once the AGENT.md §8.4 files and the neutral name exist; accept the risk in writing | Matches AGENT.md §1 and the maintainer's goal; public prior art exists; no external dependency | Legal and takedown exposure of a public repository implementing stream decryption; account risk unchanged; a complaint needs a fast reaction |
| **C. Public core, Deezer provider kept private** | Public crates for domain, interface, audio and local sources; Deezer provider kept in a separate private repository | Reduces exposure of the decryption code | Splits the architecture and removes the Deezer provider from the showcase; extra maintenance; the public app does not reach the stated goal |
| **Minimal option: defer** | Stay private and revisit the question at M5 | No immediate exposure; no work now | Does not reach the public-showcase goal; nothing is resolved |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Fit with the maintainer's goal (public showcase) | 30 % | Reaches the public-showcase goal of AGENT.md §1 and the maintainer's decision |
| C2 Legal and takedown exposure | 25 % | 5 = lowest exposure |
| C3 Feasibility now without external dependency | 20 % | Can be done without a lawyer, budget or approval |
| C4 Public prior art and precedent | 10 % | Comparable projects are public |
| C5 Simplicity and maintenance cost | 15 % | One repository, no split, no extra process |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (30 %) | 3 | 5 | 4 | 1 |
| C2 (25 %) | 2 | 1 | 3 | 2 |
| C3 (20 %) | 1 | 5 | 3 | 5 |
| C4 (10 %) | 1 | 4 | 4 | 1 |
| C5 (15 %) | 5 | 4 | 2 | 5 |
| **Weighted total** | **2.45** | **3.75** | **3.25** | **2.65** |

Scoring rationale: B has the best goal fit, feasibility, precedent and simplicity and wins on the weighted total, but has the worst score on legal exposure (C2). The maintainer knows this and accepts it. A depends on a lawyer; C splits the product; the minimal option leaves the question open.

## Decision

Adopt **Option B: make the repository public without prior legal advice**.

- Dated maintainer decision of 2026-12-27 (answer to the repository-visibility question in `docs/g1/report.md` §6; recorded in `STATE.md` session 8): the maintainer has no legal advice and chooses "public direct". No legal opinion is obtained before opening.
- The maintainer knowingly accepts the risks recorded in G0 report R1 and R5, ADR 0015 and the threat model: legal request, DMCA takedown or other action against the public repository; account suspension; endpoint breakage; legal uncertainty of stream decryption. This ADR records an accepted risk; it does not make the interface legal or authorised by Deezer.
- Conditions before the repository becomes public (no silent opening):
  1. The open-source files required by AGENT.md §8.4 exist: `README.md` (unofficial status, risks, non-affiliation, license), `LICENSE-MIT`, `LICENSE-APACHE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` with a real contact channel, and `SECURITY.md` with a real reporting channel (M1 deliverables).
  2. The neutral public product name (G0 decision D3) is chosen and used in the README and repository metadata; until then the working name "Deezly" is not used for a public opening.
  3. The CI secret scan passes on the full history (`gitleaks git`), and no secret, key, ARL or personal data is in the tree or history.
  4. The remote is created under the maintainer's GitHub account and the history is pushed; the visibility change and push are recorded in `STATE.md`.
- What replaces what (AGENT.md R7): the repository-visibility condition "private until legal advice" is superseded by this ADR in `docs/g0/report.md` R1 and R5, `docs/g0/decision.md` §8, `docs/g0/goal-clarification.md` §3–§4, `docs/g0/project-letter.md`, `docs/compliance/deezer.md` Q-C6 and §8, `docs/security/threat-model.md` TM-03 and residual risks, ROADMAP M1 criterion 5 and M5 criterion 7, SPEC §6 constraints, and ADR 0011 (context and re-examination), ADR 0012 (context and cost note), ADR 0013 (context) and ADR 0015 (context and legal and publication). The technical decisions of those ADRs are unchanged and their accepted text is not edited; public binary release remains governed by ADR 0013.
- Cost: GitHub-hosted standard runners are free for public repositories; the private-repository cost limit of ADR 0012 no longer applies. Public binary release, signing, notarization and updates remain governed by ADR 0013 and are decided at M5.
- Guardrails of ADR 0015 and AGENT.md R4 are unchanged: no key or secret in the repository, ARL only in the Keychain, runtime key retrieval, in-memory audio, no download or export, rate limiting, paid accounts, listen reporting, unofficial notice, neutral name.

## Consequences

- Positive: the repository can become the public engineering showcase of AGENT.md §1 as soon as the M1 open-source files exist; no dependency on a lawyer; CI minutes are free.
- Negative: the legal and takedown exposure of a public repository is accepted without legal advice; a complaint would require a fast reaction; the maintainer carries the residual risk.
- Accepted debt: Q-C6 (legal review) stays open as "not obtained"; there is no prior legal clearance or legal insurance.

## Re-examination conditions

- Deezer, GitHub or a lawyer sends a complaint, DMCA notice or legal request: report to the maintainer the same day; make the repository private or remove or disable the Deezer provider if needed, and record the decision in a new ADR or a dated report.
- A legal opinion is obtained and contradicts this decision: new ADR.
- Deezer changes its terms, blocks the interface, or the M3 live check contradicts a guardrail: apply the re-examination conditions of ADR 0015.
- A secret, credential, ARL or personal data is found in the public history: treat it as a security incident (AGENT.md §9), remove it and rotate if needed, record the incident.
- The maintainer chooses the neutral public name (G0 D3): record it before the public opening.

## Sources

- Maintainer decision of 2026-12-27 ("Non on fais public direct, comme spotifast ils ont pas de prblm eux"; answer to `docs/g1/report.md` §6), recorded in `STATE.md` session 8.
- `docs/research/2026-12-26-native-clients-prior-art.md` (Spotifast, public unofficial Deezer players, 2021 Deezer DMCA notice, not-verified list).
- `docs/research/2026-12-27-platform-distribution-ci.md` §3 (GitHub Actions: public repositories free; private $12/month included, $0.062/min macOS after).
- `docs/g0/report.md` §4 R1 and R5; `docs/compliance/deezer.md` Q-C6; AGENT.md §1, §8.4; SPEC REQ-211; ROADMAP M1 and M5.
