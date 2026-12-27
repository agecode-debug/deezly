# ADR 0002 — Workspace Structure and Crate Boundaries

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-101, REQ-102, REQ-103, REQ-104, REQ-201; AGENT.md §7.A; ADR 0003–0009, ADR 0015

## Context and constraints

- The domain core must not depend on any concrete provider or UI framework (REQ-102, REQ-103).
- Adding or removing a provider must touch only its module and its registration (REQ-102).
- Providers are Deezer (unofficial, primary, ADR 0015), local library (secondary, M3), a fictitious provider for tests (REQ-201) and OpenSubsonic later if scheduled (D4).
- Error sets and the capability model are closed value types (REQ-104, REQ-105).
- AGENT.md §7.A asks for a strict dependency rule and a proof by a second provider; it also warns against generalising before two real use cases (YAGNI).
- One language for the product (ADR 0004: Rust UI); a Cargo workspace enforces boundaries at compile time.

## Questions

1. How is the code split into crates, and what is the dependency rule?
2. Where do provider registration and interface-to-core communication live?
3. How is the "add a provider without touching core or UI" requirement verified?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Layered workspace, 10 crates** | `deezly-domain` at the centre; provider, audio, store, keychain crates depend only on it; `deezly-app` is the composition root; `deezly-ui` is the only binary crate | Compiler-enforced boundaries; providers isolated; test helper crate for the contract suite; easy to review dependency direction | More crates and Cargo manifests; compile units |
| B. Single crate with modules | One `deezly` crate, modules by folder | Simplest build | Boundaries depend on discipline; a UI module can call a provider directly; REQ-102/103 not verifiable by the compiler |
| C. Two crates (core + UI) | One big core crate with providers and audio inside | Fewer manifests | Provider isolation weak; audio/store dependencies leak into everything |
| D. Micro-crates per feature | One crate per entity or operation | Extreme isolation | Over-engineering; violates YAGNI; slow builds |
| Minimal option: one crate, one binary | Monolith | Fastest start | Fails REQ-102/103 review and AGENT.md §7.A proof |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Boundary enforcement (REQ-102/103) | 30 % | Can a wrong dependency be caught mechanically? |
| C2 Provider isolation and registration | 20 % | Add/remove a provider only in its crate plus one registration site |
| C3 Simplicity and YAGNI | 20 % | Smallest structure that passes the proof |
| C4 Readability for an external reviewer | 20 % | Architecture visible from the tree and Cargo files |
| C5 Test ergonomics | 10 % | Shared contract suite easy to run for every provider |

## Scoring (1–5)

| Criterion (weight) | A | B | C | D |
|---|---|---|---|---|
| C1 (30 %) | 5 | 2 | 3 | 4 |
| C2 (20 %) | 5 | 2 | 3 | 5 |
| C3 (20 %) | 4 | 5 | 4 | 1 |
| C4 (20 %) | 5 | 3 | 3 | 2 |
| C5 (10 %) | 4 | 3 | 3 | 3 |
| **Weighted total** | **4.70** | **2.90** | **3.20** | **3.10** |

## Decision

Adopt **Option A** with the following crates, all under `crates/`:

| Crate | Kind | Responsibility | May depend on (workspace crates) |
|---|---|---|---|
| `deezly-domain` | library | Entities (Track, Album, Artist, Playlist), identifiers, queue and playlist rules, search query type, capability model, normalised `ProviderError`, `MusicProvider` port, `CredentialStore` port, `Page`/cursor types | none (only general-purpose crates: serde, thiserror, async-trait) |
| `deezly-provider-contract` | test helper | Shared contract test suite run by every provider implementation (REQ-201/202) | domain |
| `deezly-provider-fake` | library (dev/test) | Fictitious provider with in-memory data, fault injection hooks | domain (dev-dependency: contract) |
| `deezly-provider-local` | library | Local files: tag reading (lofty), library index feed, file streams (read-only) | domain, store (index persistence via store port only if needed; otherwise domain port) |
| `deezly-provider-deezer` | library | Unofficial Deezer provider under guardrails (ADR 0015): gateway/media/public API clients, ARL session, rate limiter, in-memory stream decryption, listen reporting | domain (HTTP/crypto crates from ADR 0015) |
| `deezly-audio` | library | Decode (Symphonia), resample (rubato), output (cpal), ring buffer (rtrb), playback pipeline controller | domain |
| `deezly-store` | library | SQLite persistence (rusqlite): settings, local library index, playlists, queue snapshot, metadata cache, migrations, corruption quarantine (ADR 0008, 0009) | domain |
| `deezly-keychain` | library | Keychain credential store (security-framework) and in-memory fake implementation | domain |
| `deezly-app` | library | Composition root and application services: provider registry, playback orchestration, queue state, cache policy calls, listen report trigger, auth orchestration, command/event API for the UI, logging setup | all non-UI crates |
| `deezly-ui` | binary `deezly` | egui/eframe interface, macOS integration (menus, Now Playing, notifications, Reduce Motion), localisation, settings screens; reads `deezly-app` view state and sends commands | `deezly-app`, `deezly-domain` |

**Dependency rules (enforced by review, then by an automated dependency test at M2):**

1. `deezly-domain` depends on no other `deezly-*` crate and has no I/O, no async runtime, no HTTP, no database, no UI.
2. Provider crates depend only on `deezly-domain` (plus third-party crates). A provider never depends on audio, store, keychain, app or UI.
3. `deezly-ui` references no concrete provider crate (`deezly-provider-*`); it displays capabilities and errors defined by the domain and commands exposed by `deezly-app` (REQ-103).
4. Provider construction and registration live only in `deezly-app/src/providers.rs` (registry list plus constructor). Adding a provider adds its crate, one dependency line in `deezly-app/Cargo.toml`, and one registry entry (REQ-102).
5. `deezly-app` is the only crate that wires ports to implementations; domain services receive trait objects (`Arc<dyn MusicProvider>`, `Arc<dyn CredentialStore>`, store traits).
6. The local provider's library index persistence goes through a `LibraryIndex` port implemented by `deezly-store`; the provider does not open the database itself.

**Data flow:** UI → command enum (via `AppHandle`, non-blocking) → `deezly-app` supervisor → domain services and provider/store/audio ports → events and immutable view-model snapshots → UI repaint.

**Proof plan (AGENT.md §7.A):**

- M2: fake provider registered; contract suite passes; a test reads `cargo metadata` and asserts the dependency rules above (no provider crate reachable from `deezly-ui`; no UI crate from any library).
- M3: local provider registered while `deezly-domain` and `deezly-ui` are unchanged for that addition.
- OpenSubsonic (if scheduled) is a new provider crate and one registry entry; no other change.

## Consequences

- Positive: boundaries are compile-time facts; providers are independently testable with the contract crate; reviewers see the architecture in the tree.
- Negative: more manifests; some data types crossing crates need `pub` surface and documentation (`missing_docs`).
- Accepted debt: `deezly-keychain` is small; keep it separate because credentials have a distinct threat model (ADR 0007). Merge is possible if it stays under a trivial size at M3.

## Re-examination conditions

- Two crates always change together across two consecutive milestones → merge them.
- A provider needs a store or audio dependency directly → revisit the port instead of loosening the rule.
- Build or CI time grows because of crate count → consider grouping test-only crates.
- The contract suite cannot express a new provider's semantics (e.g., OpenSubsonic) → revisit ADR 0006 with this ADR.

## Sources

- SPEC REQ-101–106, REQ-201, REQ-202; AGENT.md §7.A, §8.1
- `docs/research/2026-12-26-native-clients-prior-art.md` (provider split in prior art)
