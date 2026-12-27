# ADR 0017 — Public Product Name: Deezly

- Status: Accepted (maintainer decision, 2026-12-27)
- Date: 2026-12-27
- Related: G0 decision D3; SPEC REQ-211; AGENT.md R7; ADR 0016; `docs/g1/report.md` §4
- Evidence: `docs/compliance/deezer.md` Q-C3 and §6 rule 7; `docs/g0/report.md` §2 D3; `STATE.md` session 9

## Context and constraints

- The working name is "Deezly". The bundle identifier `app.deezly.music`, the Keychain service `app.deezly.music.credentials` and the Application Support directory use it and stay stable across any future rename (ADR 0007, ADR 0009, ADR 0013).
- The compliance analysis Q-C3 notes that "Deezly" is derived from "Deezer": Deezer developer terms §III.1 and §XI prohibit association or implied partnership with third-party brands without consent, and §VI protects the Deezer trademark. It recommends renaming before any public announcement.
- G0 decision D3 offered a neutral public name chosen before any public announcement, with "Deezly" as a working name only. It was left open at G0 and G1.
- On 2026-12-27 the maintainer chose to keep "Deezly" publicly ("Moi je préfer Deezly") after being told that publishing under this name accepts a brand and trademark risk. The public repository opening (ADR 0016, M1) needs the public name.
- The project shows a prominent unofficial, non-affiliated notice and uses no Deezer logo, icon, or font (REQ-211, ADR 0015).

## Questions

1. Which public product name does the project use for the public repository and the application?
2. Which guardrails keep the name from suggesting an affiliation with Deezer?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Keep "Deezly" publicly** (chosen) | Public repository, README and display name use "Deezly" | Consistent with existing documents and the bundle identifier; no rename work before opening; the maintainer's preference | Name derived from Deezer: trademark and implied-affiliation risk; a Deezer objection could force a rename |
| **B. Neutral public name** | Choose a new neutral name before opening | Removes the brand risk; follows Q-C3 | Rename README, repository, display name and notices before opening; the maintainer does not prefer it |
| **Minimal option: no public name yet** | Keep "Deezly" as working name and stay private | No brand decision now | Blocks the public opening decided in ADR 0016 |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Maintainer preference and consistency with the existing identity | 30 % | Keeps the existing name, bundle identifier, documents, and the maintainer's choice |
| C2 Brand and trademark exposure | 30 % | 5 = lowest exposure |
| C3 Time to public opening | 20 % | Avoids a rename before the M1 opening |
| C4 Alignment with compliance recommendation Q-C3 | 20 % | Follows the recommendation of a neutral name |

## Scoring (1–5)

| Criterion (weight) | A | B | Minimal |
|---|---|---|---|
| C1 (30 %) | 5 | 2 | 5 |
| C2 (30 %) | 1 | 5 | 1 |
| C3 (20 %) | 5 | 2 | 1 |
| C4 (20 %) | 1 | 5 | 1 |
| **Weighted total** | **3.00** | **3.50** | **2.20** |

Scoring rationale: B has the best weighted total because it lowers the brand risk (C2, C4). The maintainer was informed of that risk and chose A explicitly; the accepted-risk decision below overrides the score.

## Decision

Adopt **Option A: keep "Deezly" as the public product name**.

- Dated maintainer decision of 2026-12-27 (`STATE.md` session 9): the public GitHub repository, the README, and the application display name use "Deezly".
- The maintainer knowingly accepts the brand and trademark risk described in Q-C3. No trademark search has been done and legal advice has not been obtained (ADR 0016).
- Guardrails unchanged: the prominent notice "Deezly is an unofficial client. It is not affiliated with, endorsed by, or sponsored by Deezer. It plays music using your own paid Deezer account." appears in the README, on onboarding and on the About screen (REQ-211, ADR 0015); no Deezer logo, icon, or font; no domain name or handle implying affiliation; original icon and branding.
- The bundle identifier `app.deezly.music` and the Keychain service `app.deezly.music.credentials` stay unchanged.
- This ADR supersedes, for the product name only, the "neutral public product name" condition of ADR 0016 and the neutral-name wording of REQ-211 (SPEC 0.2.2). Q-C3 stays open as a brand risk accepted by this decision.

## Consequences

- Positive: one name throughout the repository, documents and bundle; no rename before the M1 opening; the maintainer's preference is respected.
- Negative: brand and trademark exposure; a Deezer objection or a trademark conflict could require renaming the display name, README and repository. The bundle identifier can stay.
- Accepted debt: no trademark search; no legal clearance.

## Re-examination conditions

- Deezer or its representatives object to the name, or a trademark conflict is identified: rename the public product in a new ADR; keep the bundle identifier for data continuity.
- Legal advice contradicts keeping the name: new ADR.
- The maintainer changes preference: new ADR.

## Sources

- Maintainer decision of 2026-12-27 (`STATE.md` session 9).
- `docs/compliance/deezer.md` Q-C3 and §6 rule 7; `docs/g0/report.md` §2 D3; SPEC REQ-211; ADR 0015; ADR 0016.
