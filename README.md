# Deezly

Deezly is a native macOS music client written in Rust. It is an unofficial Deezer client for the listener's own paid account, built to host other providers through one provider contract.

[![CI](https://github.com/agecode-debug/deezly/actions/workflows/ci.yml/badge.svg)](https://github.com/agecode-debug/deezly/actions/workflows/ci.yml)

> **Deezly is an unofficial client.** It is not affiliated with, endorsed by, or sponsored by Deezer. It plays music using your own paid Deezer account.

## Status

Early development. Gates G0 (scope and compliance) and G1 (architecture) are closed: the architecture, non-functional budgets, threat model, and ADRs 0001–0017 are accepted. Milestone M1 (closed 2026-12-27) provides the workspace skeleton, license files, CI configuration, and the bundle script. Milestone M2 (domain core and provider contract, closed 2026-12-30) provides: provider-agnostic domain models and rules with property tests, a versioned SQLite local store, a shared provider contract suite passing against the fictitious provider and a local fixture provider, the provider registry and presentation logic, dependency-rule tests, and pinned CI check tools; 99 tests run in CI (see [docs/verification/m2-report.md](docs/verification/m2-report.md)). Milestone M3 (first real providers; **closed 2027-01-02**) has delivered the file-backed local library provider (folder scan, tag reading, read-only file streams, shared contract suite) and store schema version 2, the macOS Keychain credential store (`KeychainCredentialStore` with `security-framework` 3.7.0, in-memory `MemoryCredentialStore` for tests, dated manual checklist; decision M3-R5 resolved: option 1 accepted for M3, to re-examine at packaging), the isolated Deezer live-verification probe with a passed paid-account live gate (read-only and `--allow-writes`), the Deezer provider under the ADR 0015 guardrails (session only through `CredentialStore`, public catalogue and search, account library, rate limiter, shared contract and fault contract), the Deezer playback path (media resolution, pinned runtime key with per-session cache, striped Blowfish-CBC in-memory decryption reader, bounded CDN reads, listen reports, contract and guardrail tests), and the app wiring (provider registry and default runtime, session-expiry and sign-out orchestration, exact ADR 0015 unofficial notice text, target-restricted logging, local favourites service, storage-layer no-audio-on-disk evidence, probe `--full-track` mode); **220 tests pass** (2 manual Keychain tests skipped) plus 39 offline probe tests. The dated read-only `--full-track` paid-account live run passed on 2027-01-01 (complete FLAC track decrypted in memory and strictly decoded, 2,438 packets, 226.41 s; Keychain item absent after exit), so all six M3 exit criteria are demonstrated at M3 scope. M3 was ratified and closed by the maintainer on 2027-01-02 (decision M3-R7, deviations M3-D1 to M3-D8 accepted); the closing report is [docs/verification/m3-report.md](docs/verification/m3-report.md). The M4 plan (audio pipeline, interface with onboarding/sign-in and unofficial notice, macOS integration, metadata cache) was validated by the maintainer on 2027-01-02 (defaults M4-R1 to M4-R6 accepted); M4 is in progress with increment 1 delivered (`deezly-audio` audio engine) and increment 2 delivered (store schema version 3: settings and metadata cache with purge) and increment 3 delivered (application core supervisor actor, playback orchestration, persistence, metadata cache service and bounded rotating log files). The interface and audio output arrive in M4. **No usable application exists yet** (see [ROADMAP.md](ROADMAP.md)).

## Important risks

- Deezly plays full tracks through Deezer's undocumented web-player interface with your own session cookie. Deezer's terms forbid this use; the project records it as an accepted risk (decision D0, [ADR 0015](docs/adr/0015-unofficial-deezer-provider-under-guardrails.md)).
- The interface can break at any time. Account suspension and legal requests are possible. Guardrails and analysis: [docs/compliance/deezer.md](docs/compliance/deezer.md) and [docs/g0/goal-clarification.md](docs/g0/goal-clarification.md).
- There is no download or export feature. Audio is decrypted and decoded in memory only; streamed audio is never written to disk (REQ-209).
- The repository is public without prior legal advice ([ADR 0016](docs/adr/0016-public-repository-without-prior-legal-advice.md)).

## Requirements

- macOS 15.0 or later, Apple Silicon (arm64). Intel Macs are not supported ([ADR 0014](docs/adr/0014-minimum-macos-version-and-architectures.md)).
- Rust 1.101.0, selected automatically by `rust-toolchain.toml` (install it with [rustup](https://rustup.rs)).
- Xcode Command Line Tools (`xcode-select --install`).
- Optional local tools for the full check set: `cargo-deny` 0.22.3, `cargo-nextest` 0.9.154 and `gitleaks` 8.30.1, pinned to the official release binaries with SHA-256 verification. Run `scripts/install-check-tools.sh` (macOS arm64; installs into `target/check-tools/bin`).

## Build and checks

```sh
cargo build --workspace --locked
cargo run -p deezly-ui        # empty binary; the interface arrives in M4
scripts/bundle.sh             # builds dist/Deezly.app and signs it ad hoc
```

The checks run by CI:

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

CI installs the same pinned tool releases with `scripts/install-check-tools.sh`. Nextest fails when no test runs.

## Architecture

The workspace has ten crates (`deezly-domain`, `deezly-provider-contract`, `deezly-provider-fake`, `deezly-provider-local`, `deezly-provider-deezer`, `deezly-audio`, `deezly-store`, `deezly-keychain`, `deezly-app`, `deezly-ui`). The domain core depends on no concrete provider; the interface references no concrete provider crate; providers depend only on the domain. The rules are in [ADR 0002](docs/adr/0002-workspace-structure-and-crate-boundaries.md), the target architecture in [SPEC.md](SPEC.md) §10, and the provider contract in [ADR 0006](docs/adr/0006-provider-contract-and-capability-model.md).

## Documentation

- [SPEC.md](SPEC.md) — requirements, capability matrix, budgets, architecture.
- [ROADMAP.md](ROADMAP.md) — milestones and exit criteria.
- [STATE.md](STATE.md) — current state and decisions.
- [docs/adr/](docs/adr/) — architecture decision records (0001–0017).
- [docs/compliance/deezer.md](docs/compliance/deezer.md) — Deezer terms analysis and guardrails.
- [docs/security/threat-model.md](docs/security/threat-model.md) — threat model.
- [docs/verification/](docs/verification/) — budgets, traceability, manual checklists.
- [CHANGELOG.md](CHANGELOG.md) — notable changes.

## Security

Do not paste session cookies (ARL), decryption keys, signed media URLs or other secrets into issues, discussions or pull requests. Report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license ([LICENSE-MIT](LICENSE-MIT)), at your option. Contributions are accepted under the same dual license with a Developer Certificate of Origin sign-off. "Deezer" is used only to describe compatibility; Deezly is not affiliated with Deezer.
