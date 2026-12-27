# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once releases exist.

## [Unreleased]

### Added

- M1 (in progress): pinned Rust 1.101.0 workspace skeleton with ten crates (`crates/`), workspace lints, `.cargo/config.toml` (macOS 15.0 target), `.config/nextest.toml`, `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`; license files (`LICENSE-MIT`, `LICENSE-APACHE`); `deny.toml`; `.gitleaks.toml`; open-source files (`README.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`); CI workflows (`.github/workflows/ci.yml`, `min-os.yml`, `pr-title.yml`); bundle script and packaging (`scripts/bundle.sh`, `packaging/Info.plist`, `packaging/entitlements.plist`); traceability table (`docs/verification/traceability.md`) and M1 verification record (`docs/verification/m1-bundle-check.md`), 2026-12-27.
- ADR 0017 — Public Product Name: Deezly (Accepted, 2026-12-27; brand and trademark risk accepted by dated maintainer decision; supersedes the neutral-name condition of ADR 0016 and REQ-211 wording), 2026-12-27.
- ADR 0016 — Public Repository Without Prior Legal Advice (Accepted, 2026-12-27; supersedes the private-until-legal-advice clauses; opening conditions in `STATE.md` M1 plan), 2026-12-27.
- Phase 1 (gate G1) deliverables, 2026-12-27: Architecture Decision Records 0001–0015 (status Proposed), six dated research notes (UI stack, Rust dependencies, audio stack, platform/distribution/CI, Deezer unofficial interface, prototype results), non-functional budgets and measurement protocol (`docs/verification/nfr-budgets.md`), threat model (`docs/security/threat-model.md`), G1 gate report (`docs/g1/report.md`), `.gitignore`, and two isolated spikes (`spikes/ui-smoke`, `spikes/stack-smoke`).
- Phase 0 (gate G0) deliverables, 2026-12-26: project letter, repository memory (`STATE.md`, `SPEC.md` 0.1, `ROADMAP.md`), Deezer compliance analysis, research notes, G0 decision dossier and gate report, repository structure, and this changelog.
- Goal clarification addendum, 2026-12-26: maintainer objective confirmed as a native Rust Deezer client; conflict with AGENT.md R4/§7.C documented with options and a proposed AGENT.md amendment in `docs/g0/goal-clarification.md`; prior-art research note on Spotifast and unofficial Deezer players added.

### Changed

- 2026-12-27 (session 9): D3 answered — public product name "Deezly" kept (ADR 0017); SPEC 0.2.2 (REQ-211, §6 constraints), ROADMAP 0.2.2 (M1 plan validated, M1 in progress), compliance §10, G0 report §9, G1 report §8, STATE updated. M1 execution started: workspace skeleton, gates, open-source files, CI workflows, bundle script and traceability added; local checks and bundle verification pass (see `docs/verification/m1-bundle-check.md`). No product feature code yet.
- 2026-12-27 (G1 closed, session 8): G1-D1 validated as written and G1-D2 approved; ADRs 0001–0012 and 0015 moved to Accepted, so ADRs 0001–0016 are all Accepted; gate G1 closed (`docs/g1/report.md` §7). New ADR 0016 records the maintainer decision to make the repository public without prior legal advice (accepted risk; opening conditions: AGENT.md §8.4 files, neutral public name, full-history secret scan). SPEC 0.2.1, ROADMAP 0.2.1, G0 report §8, compliance §9, threat model, NFR budgets status, project letter, and the M1 plan in `STATE.md` (awaiting validation) updated. License MIT OR Apache-2.0 approved. No product code yet.
- 2026-12-27 (G1 partial answers): G1-D3 and G1-D4 approved, ADR 0014 and ADR 0013 moved to Accepted; G1-D5 approved (paid Deezer account at M3); G1-D1 and G1-D2 pending (license explanation requested); repository visibility question raised (stated public repository vs private-until-legal-advice rule); no Apple Developer membership and no 120 Hz / macOS 15 hardware. Recorded in `STATE.md` session 7 and `docs/g1/report.md` §6.
- 2026-12-27: G0 validated by maintainer decision D1 and closed; git repository initialised, Phase 0 committed on `docs/phase-0-g0` (`1cdad1a`); `SPEC.md` 0.2 (capability matrix consolidated, NFR budgets quantified, target architecture), `ROADMAP.md` 0.2 (G0 closed, G1 awaiting validation), `docs/g0/report.md` §7 addendum, `docs/compliance/deezer.md` §8 addendum, `STATE.md`.
- 2026-12-26 (decision D0): `AGENT.md` amended (§1 mission, R4 Deezer exception and guardrails, §7.C last bullet) after maintainer approval. Phase 0 deliverables revised for trajectory E (unofficial Deezer client): `SPEC.md` 0.1.1 (48 requirements, guardrails REQ-206 to REQ-211), `ROADMAP.md` 0.1.1 (Deezer provider first in M3, local library secondary), `docs/compliance/deezer.md` (§3.1 accepted-risk classifications, §6 rules revision), `docs/g0/project-letter.md`, `docs/g0/decision.md` §8, `docs/g0/report.md`, `docs/g0/goal-clarification.md` §8 decision record, `STATE.md`.
