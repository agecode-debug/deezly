# ADR 0011 — Project License and Dependency License Policy

- Status: Accepted (gate G1, 2026-12-27; maintainer decisions G1-D1 and G1-D2, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC NFR-010, REQ-801, REQ-803; AGENT.md §8.1, §8.4, §9; ADR 0001, ADR 0012, ADR 0013
- Evidence: `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-platform-distribution-ci.md`, `docs/g0/report.md` §4

## Context and constraints

- The repository is a public engineering showcase (AGENT.md §1); the LICENSE is chosen by ADR (REQ-803, AGENT.md §8.4).
- Dependency license allowlist and vulnerability audit run in CI (REQ-801, NFR-010); third-party notices are produced as required.
- Verified dependency licenses (crates.io API, 2026-12-27): most selected crates are MIT, Apache-2.0, or MIT OR Apache-2.0; **Symphonia 0.6.1 is MPL-2.0**; `objc2-app-kit` is Zlib OR Apache-2.0 OR MIT. No GPL/LGPL/AGPL dependency is planned.
- Distribution is outside the Mac App Store in v1 (ADR 0013); Apple imposes no license condition on Developer ID distribution, and the App Store is not planned.
- Repository stays private until legal advice on the unofficial Deezer provider (`docs/g0/report.md` §4 R1, R5). The license choice does not change that: publication is a separate maintainer decision.
- Rust ecosystem convention: dual MIT OR Apache-2.0 for applications and libraries.

## Questions

1. Which license does the project use?
2. Which dependency licenses are allowed, and how is compliance enforced?
3. What are the obligations for the project and for contributors?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Dual MIT OR Apache-2.0** | The user picks either license | Rust ecosystem norm; maximum reuse and contribution comfort; Apache-2.0 adds an express patent grant and patent retaliation while MIT stays simple; compatible with MIT, Apache-2.0, MPL-2.0 and Zlib dependencies | Two license files and a short README license note; Apache-2.0 requires keeping NOTICE-like attributions if any exist |
| B. Apache-2.0 only | Single permissive license with patent terms | Strong patent grant; one text | Less usual for small Rust apps; some corporate users prefer MIT for simplicity; same practical obligations |
| C. MPL-2.0 | File-level copyleft | Matches Symphonia's license; modifications to project files stay open | Less attractive for reuse; needs careful file-level notices; more explanation for contributors |
| D. GPL-3.0-or-later | Strong copyleft | Guarantees derivatives stay open | Deters reuse in closed or internal tools; a showcase is better served by permissive terms; potential friction with App Store rules if that ever changes |
| Minimal option: no license | All rights reserved by default | Nothing to write | Fails REQ-803; nobody may legally reuse or contribute; not an option for an open-source showcase |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Ecosystem compatibility and contribution ease | 30 % | Familiar to Rust users and corporate contributors |
| C2 Reuse and showcase reach | 20 % | Others can learn from and reuse code with minimal friction |
| C3 Compatibility with the dependency licenses | 20 % | MIT, Apache-2.0, MPL-2.0, Zlib dependencies can be combined and distributed |
| C4 Patent and liability position | 15 % | Express patent grant, clear warranty disclaimer |
| C5 Simplicity for a solo maintainer | 15 % | Few files, clear obligations, no legal overhead per contribution |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D | Minimal |
|---|---|---|---|---|---|
| C1 (30 %) | 5 | 4 | 3 | 2 | 1 |
| C2 (20 %) | 5 | 3 | 3 | 1 | 1 |
| C3 (20 %) | 5 | 5 | 5 | 4 | 1 |
| C4 (15 %) | 4 | 4 | 3 | 2 | 1 |
| C5 (15 %) | 3 | 4 | 3 | 2 | 5 |
| **Weighted total** | **4.55** | **4.00** | **3.40** | **2.20** | **1.60** |

## Decision

Adopt **Option A: MIT OR Apache-2.0**.

**Project license**

- `Cargo.toml` (workspace): `license = "MIT OR Apache-2.0"`. Copyright line: "the Deezly authors" (no single owner named until the maintainer confirms the public identity; AGENT.md §8.4 forbids inventing contact details).
- At M1: `LICENSE-MIT` and `LICENSE-APACHE` (verbatim texts), a License section in `README.md` stating "Licensed under either of MIT or Apache-2.0, at your option", and the official Deezer non-affiliation statement (REQ-211).
- Contributions: inbound = outbound under the same dual license; sign-off (`Signed-off-by`) in commits is requested in `CONTRIBUTING.md` at M1 (Developer Certificate of Origin), no separate CLA.
- The license does not cover third-party trademarks; "Deezer" is used only to describe compatibility, with the non-affiliation notice.

**Dependency license policy (allowlist, fail closed)**

- Enforced by `cargo-deny` 0.22.3 (`licenses` check) in CI on every push and pull request, plus `bans`, `advisories` and `sources` checks (ADR 0012).
- Allowed SPDX identifiers in `deny.toml`:
  - `MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `MPL-2.0`, `Unicode-3.0`, `CC0-1.0`.
- Everything else is denied, in particular `GPL-*`, `LGPL-*`, `AGPL-*`, `SSPL-*`, `BUSL-*`, source-available and unknown/custom licenses. A crate without a license field is denied.
- `MPL-2.0` is allowed because its copyleft is file-level: allowed for unmodified dependencies (Symphonia); modifying an MPL-licensed dependency in-tree would require publishing the modified file's source, so patches to MPL crates are avoided or sent upstream; the license text is included in third-party notices.
- Sources: only the crates.io registry; git dependencies are denied by default and need an ADR or explicit maintainer decision.
- Duplicates: `multiple-versions = "warn"` in `deny.toml`; the CI log is reviewed on each dependency change; new duplicate versions are justified in the pull request that adds them.
- Vulnerability advisories: `advisories` check fails on any vulnerability in the dependency tree; exceptions must be a documented, dated entry in `deny.toml` with a linked issue and an expiry review date.
- Third-party notices: generated from `Cargo.lock` at release time (M5), including license texts for MIT/Apache/MPL/Zlib dependencies; the generating tool is chosen and pinned at M5. The notices file ships in the app bundle and repository release assets.
- New dependency rule: each new dependency is justified in its pull request (role, license, maintenance, alternatives); AGENT.md §3.2 treats a heavy dependency as a decision for the maintainer.

## Consequences

- Positive: permissive dual license familiar to Rust contributors; dependency rules enforced mechanically; the MPL-2.0 dependency is explicitly accounted for; no hidden copyleft in the product.
- Negative: two license texts to keep; allowlist must be updated deliberately when a legitimate new license appears; Apache-2.0 attribution details for dependencies are completed only at release.
- Accepted debt: the third-party notice tool is not chosen at G1; no `NOTICE` file exists yet because none of the planned dependencies requires one (verified at M1 by cargo-deny output).

## Re-examination conditions

- A needed dependency carries a license outside the allowlist (update this ADR with a legal-risk note, or find another crate).
- Distribution through the Mac App Store is considered: re-examine compatibility of each license with App Store terms before any submission.
- The maintainer wants a single license (MIT only or Apache-2.0 only): new ADR superseding this one.
- Public release decision (legal advice on the unofficial provider) may require additional disclaimers; it does not change the license by itself.

## Sources

- `docs/research/2026-12-27-rust-dependencies.md` §2–§3 (license column of every selected crate; cargo-deny 0.22.3; gitleaks 8.30.1)
- SPEC NFR-010, REQ-801, REQ-803; AGENT.md §8.1, §8.4, §9
- `docs/g0/report.md` §4 R1, R5 (private repository until legal advice)
