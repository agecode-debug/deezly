# Contributing to Deezly

Deezly is in early development. Contributions, reviews, and issue reports are welcome. Read this file and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) first.

## Setup

- macOS 15 or later on Apple Silicon, with Xcode Command Line Tools (`xcode-select --install`).
- [rustup](https://rustup.rs); the pinned toolchain (Rust 1.101.0) is selected by `rust-toolchain.toml`.
- Local check tools: `cargo-deny` 0.22.3, `cargo-nextest` 0.9.154 and `gitleaks` 8.30.1. Run `scripts/install-check-tools.sh` to download the pinned official release binaries (SHA-256 verified) into `target/check-tools/bin`, then add that directory to `PATH`.

## Checks

Run the same checks as CI before you open a pull request:

```sh
scripts/install-check-tools.sh
export PATH="$PWD/target/check-tools/bin:$PATH"
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo nextest run --workspace --all-features --locked --profile ci
cargo test --workspace --doc --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo deny --locked check
gitleaks git --config .gitleaks.toml --redact --no-banner
```

Nextest fails when no test runs. Add a test or a dated manual checklist for every behavior change.

## Branches, commits and pull requests

- Branch from `main`: `feat/<scope>`, `fix/<scope>`, `docs/<scope>`, or `chore/<scope>`.
- Use [Conventional Commits](https://www.conventionalcommits.org/): `docs(adr): add ADR 0017`, `feat(domain): add queue rules`. Pull request titles are checked by the `pr-title` workflow.
- Sign off every commit: `git commit -s` adds `Signed-off-by`. This is the Developer Certificate of Origin; there is no CLA. Contributions are inbound = outbound under MIT OR Apache-2.0. The `dco` check verifies the trailer on every commit of a pull request.
- One topic per pull request. `main` stays buildable. Direct pushes are disabled; required checks are `ci`, `pr-title` and `dco`.
- Reference the requirement (`REQ-xxx`) or ADR that a commit applies when one exists.

## Decisions and documentation

- Structural decisions listed in `AGENT.md` §6.2 need an ADR in `docs/adr/` before implementation. Copy the structure of an existing ADR: context, questions, at least two credible options plus the minimal option, weighted criteria defined before scoring, decision, consequences, re-examination conditions, sources.
- ADRs are append-only. An accepted ADR is replaced by a new ADR that cites it; only the maintainer moves an ADR to Accepted.
- Verification sources go to `docs/research/` (URL, date, version) and evidence to `docs/verification/`. Never state a version, API, or performance figure without a source or a measurement.
- Product scope is fixed by `SPEC.md`. Do not add features outside it without a written proposal.
- Repository content (code, comments, docs, commits) is in English.

## Code rules

- Rust 1.101.0, edition 2024. Formatting and Clippy (all, pedantic, nursery, cargo; warnings denied) must pass; the documented allow list is in the workspace `Cargo.toml` (ADR 0012) and every `#[expect]` or `#[allow]` carries a reason.
- No `unwrap`, `expect`, `panic!`, `todo!` or `unimplemented!` in production code, except an `unwrap` on an invariant that cannot fail, justified in a comment. No `unsafe` outside the narrow macOS modules allowed by ADR 0004 (with a `SAFETY` comment and tests).
- Public items are documented (`missing_docs` is denied).
- Providers depend only on the domain; the interface never references a concrete provider; provider construction lives only in `deezly-app` (ADR 0002).
- Never commit a secret, real ARL cookie, decryption key, signed media URL, or personal data. Use synthetic fixtures generated in test code. No real network access to Deezer in CI (ADR 0015).

## Security and conduct

- Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). Do not open a public issue for a vulnerability.
- Participation follows [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Report unacceptable behavior to the maintainer through GitHub (@agecode-debug).
