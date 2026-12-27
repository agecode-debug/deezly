# ADR 0001 — Rust Version and MSRV Policy

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC NFR-001, REQ-801, REQ-802; `docs/research/2026-12-27-rust-dependencies.md` §1
- Evidence: crates.io API and official Rust sources consulted on 2026-12-27

## Context and constraints

- The reference machine has rustc/cargo 1.99.1 (rustup 1.29.3, toolchains `stable` and `1.98.1`).
- The latest stable Rust release on 2026-12-27 is **1.101.0** (2026-12-24); Rust ships every six weeks with occasional point releases.
- Deezly is an application, not a published library crate. Cargo's own guidance says the simplest policy is to use the latest Rust; RFC 3537 notes that applications may pin their toolchain in `rust-toolchain.toml`.
- The selected dependencies require at most Rust 1.95 (egui/eframe), 1.95 (cargo-deny), 1.91 (cargo-nextest); all are compatible with 1.101.0.
- AGENT.md §8.1 requires a stable toolchain pinned in project configuration and a written MSRV policy.

## Questions

1. Which Rust version is pinned in the repository?
2. What MSRV (minimum supported Rust version) does the project promise, and how is the toolchain updated?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Pin the latest stable (1.101.0)** | `rust-toolchain.toml` with `channel = "1.101.0"`, edition 2024, workspace `rust-version = "1.101"` | Reproducible locally and in CI; current compiler and lints; newest dependencies supported; one toolchain to test | rustup must download 1.101.0 at M1 (one-time, network); a new release every six weeks needs a deliberate update |
| B. Pin the locally installed 1.99.1 | Same mechanism, older channel | No download now | Two stable releases behind; loses fixes and lints; no benefit for an app |
| C. Unpinned `stable` channel | No exact version | Always current | Non-reproducible builds; CI and local drift; breaks "pinned toolchain" requirement |
| Minimal option: pin nothing, document a version | No toolchain file | Least files | Fails REQ-802/NFR-001 (toolchain pinned in configuration); rejected |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Reproducibility | 35 % | Same compiler locally and in CI; stable behaviour over time |
| C2 Security and currency | 25 % | Compiler/platform fixes; supported compiler |
| C3 Dependency compatibility | 20 % | Satisfies every selected crate's `rust-version` |
| C4 Cost and simplicity | 20 % | Setup and maintenance effort |

## Scoring (1 worst – 5 best)

| Criterion (weight) | A | B | C |
|---|---|---|---|
| C1 Reproducibility (35 %) | 5 | 5 | 1 |
| C2 Security and currency (25 %) | 4 | 2 | 5 |
| C3 Dependency compatibility (20 %) | 5 | 4 | 5 |
| C4 Cost and simplicity (20 %) | 4 | 5 | 5 |
| **Weighted total** | **4.55** | **4.05** | **3.60** |

## Decision

Adopt **Option A**.

- `rust-toolchain.toml` at the repository root: `channel = "1.101.0"`, `profile = "minimal"`, `components = ["rustfmt", "clippy"]`, `targets = ["aarch64-apple-darwin"]`.
- Workspace `Cargo.toml`: `edition = "2024"`, `resolver = "3"`, `rust-version = "1.101"`.
- **MSRV policy**: the pinned toolchain is the only supported toolchain. Deezly does not claim support for older compilers. Each new stable release is evaluated in its own pull request (within two release cycles) and the pin is raised after CI passes. Dependency additions must not raise the required compiler above the pinned version without an ADR update.
- CI reads the toolchain from `rust-toolchain.toml` (no second version string to maintain).
- The M1 plan includes installing 1.101.0 with rustup on the reference machine.

## Consequences

- Positive: reproducible builds; edition 2024 and current lints available; no MSRV matrix to test.
- Negative: initial toolchain download; a six-week maintenance ritual.
- Accepted debt: none. If a crate is ever published from this repository, a separate MSRV policy ADR is required.

## Re-examination conditions

- A selected dependency requires a Rust version newer than the pinned one.
- A compiler regression blocks CI or a release.
- The project decides to publish crates or support an older toolchain.
- Rust changes its release cadence or edition policy.

## Sources

- https://blog.rust-lang.org/releases , https://blog.rust-lang.org/2026/12/24/Rust-1.101.0 , https://blog.rust-lang.org/2026/10/15/Rust-1.99.1/
- https://rust-lang.github.io/rustup/overrides.html (rust-toolchain.toml)
- https://doc.rust-lang.org/cargo/reference/rust-version.html , https://rust-lang.github.io/rfcs/3537-msrv-resolver.html
- crates.io API (rust-version fields), 2026-12-27: `docs/research/2026-12-27-rust-dependencies.md`
