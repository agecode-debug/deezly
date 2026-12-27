# ADR 0006 — Provider Contract and Capability Model

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC O2, REQ-102–REQ-106, REQ-201, REQ-202, REQ-301, REQ-307, REQ-401; AGENT.md §7.A; ADR 0002, ADR 0003, ADR 0015
- Evidence: `docs/research/2026-12-27-rust-dependencies.md`, `docs/research/2026-12-27-deezer-unofficial-interface.md`, `docs/research/2026-12-26-native-clients-prior-art.md`

## Context and constraints

- The domain core depends on no concrete provider, and adding or removing a provider touches only its module and its registration (REQ-102).
- The UI references no concrete provider; it reads declared capabilities and hides or disables unsupported actions with an explanation (REQ-103, REQ-106).
- Provider errors are normalised into a closed set and keep their cause (REQ-104).
- Every provider declares the same twelve capabilities: catalogue metadata, search, full playback, previews, playlists, favourites, lyrics, audio quality options, radio, pagination, rate budget, authentication (REQ-105).
- Every provider passes the same contract test suite; CI never contacts a real provider (REQ-201, REQ-202).
- Provider differences that the model must express: the local provider has no network, no authentication and no rate budget; the Deezer provider has a rate budget, quality tiers limited by subscription and an account library; the fake provider injects faults for tests.
- AGENT.md §7.A requires proof by a second provider and warns against generalising before two real use cases (YAGNI).

## Questions

1. What shape does the provider port have (one trait, several traits, enum)?
2. How are capabilities declared, and how does the UI use them without provider-specific conditions?
3. How are pagination, errors and cancellation expressed in the contract?
4. What does the shared contract suite verify?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. Single object-safe async port + capability value + cursor pages** | One `MusicProvider` trait (`async_trait`, `Send + Sync`) with method groups; `Capabilities` value type; `Page<T>` with an opaque `Cursor`; closed `ProviderError`; shared contract crate | Compile-time isolation; one mock surface per provider; capability-driven UI; simple to document and test; matches the 12-capability requirement directly | One wide trait; adding a capability touches the trait and every provider (acceptable at three providers) |
| B. Per-capability traits | `MetadataSource`, `SearchSource`, `PlaylistSource`, `PlaybackSource`… composed per provider | Granular mocking | More traits and adapter code; capability queries must still be answered separately; no gain at three providers |
| C. Enum of providers | `enum Provider { Deezer(..), Local(..), Fake(..) }` with matches in the app | No dynamic dispatch | Core and UI would match on concrete providers; breaks REQ-102/103; new provider edits core |
| Minimal option: metadata + stream only | One small trait with metadata, search and stream; no capabilities or pagination | Smallest | Fails REQ-105, REQ-106, REQ-401; UI would hard-code behaviour |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Capability honesty and UI decoupling | 25 % | UI decisions derive from declared capabilities only; no provider names in the UI |
| C2 Provider isolation and registration | 20 % | A new provider is one crate and one registry entry |
| C3 Testability with the shared contract suite | 20 % | Every provider runs the same suite against a local mock or fixtures |
| C4 Simplicity and YAGNI | 15 % | Smallest contract that passes the three known providers |
| C5 Error normalisation and cause preservation | 10 % | Closed error set, source chain intact |
| C6 Extensibility (for example OpenSubsonic) | 10 % | A later provider fits without contract redesign |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (25 %) | 5 | 4 | 3 | 1 |
| C2 (20 %) | 4 | 4 | 2 | 2 |
| C3 (20 %) | 5 | 4 | 2 | 2 |
| C4 (15 %) | 4 | 2 | 4 | 4 |
| C5 (10 %) | 4 | 5 | 3 | 2 |
| C6 (10 %) | 4 | 5 | 2 | 1 |
| **Weighted total** | **4.45** | **3.90** | **2.65** | **1.95** |

## Decision

Adopt **Option A**: one object-safe `MusicProvider` port in `deezly-domain`, a `Capabilities` value, cursor-based pages, the closed `ProviderError`, and a shared contract suite in `deezly-provider-contract` (ADR 0002).

**Port shape** (concepts fixed here; exact parameter types are finalised in `deezly-domain` at M2 without changing these concepts):

| Method group | Purpose | Gated by capability |
|---|---|---|
| `capabilities()` / `rate_budget()` | Declare support and request budget | n/a |
| `authenticate` / `account` | Validate a session, read the signed-in profile | Authentication |
| `search` | Query with optional `Cursor`, returns `Page<SearchItem>` | Search |
| `artist`, `album`, `track`, `playlist` | Entity metadata | Catalogue metadata |
| `account_playlists`, `playlist_create`, `playlist_update`, `playlist_delete` | Account library | Playlists |
| `favourites`, `set_favourite` | Account favourites | Favourites |
| `resolve_audio` | Return an `AudioSource` (async byte stream, ranged read when seekable, codec hint) for a track and quality | Full playback |
| `lyrics` | Not implemented in v1 | Lyrics (Unsupported) |

- A capability in state Unsupported is never called by the app; calling it anyway returns `ProviderError::Unsupported`.
- Playback is provider-agnostic: `resolve_audio` returns an `AudioSource`; decryption, if any, happens inside the provider (ADR 0005, ADR 0015).
- Listen reporting is a provider-internal duty (Deezer, REQ-210), not a contract method.

**Capabilities value**

- Fixed twelve fields, one per REQ-105 capability, each of type `Support`:
  - `Support::Supported`;
  - `Support::Unsupported`;
  - `Support::Conditional(Condition)` — the condition is a small domain enum (for example `SubscriptionTier`, `ServerCapability`), never a display string; the UI maps the condition to a localised explanation (REQ-705).
- Detail carried with capabilities: `AudioQuality` list (`id`, localisation key for label, codec, lossless flag, maximum sample rate and bit depth); `RateBudget` (`sustained_per_second`, `burst`; `None` for local); `AuthKind` (`None`, `SessionCookie`, `Password`, `OAuthPkce`).
- The app derives action availability, menu items and error explanations from these values only (REQ-106). Presentation logic is tested without launching the UI.

**Pagination**

- `Page<T> { items: Vec<T>, next: Option<Cursor> }`; `Cursor` is an opaque, provider-scoped, serialisable token. A cursor presented to another provider is rejected as `Unsupported` or `InvalidContent` (never panics).
- Empty pages with a `next` cursor are allowed; the contract suite bounds iteration to detect loops.

**Normalised errors (closed set)**

| Variant | Meaning | Examples |
|---|---|---|
| `Network` | Timeout, DNS, TLS, connection reset, offline | reqwest transport errors |
| `AuthExpired` | Missing, invalid, expired or revoked session; HTTP 401/403 | Deezer expired ARL |
| `RateLimited` | Quota or rate limit reached; optional `retry_after` | HTTP 429, `Retry-After` |
| `Unavailable` | Not found or temporarily unavailable | HTTP 404/5xx, region, service down |
| `Unsupported` | Capability or operation not supported by this provider | Lyrics on Deezer |
| `InvalidContent` | Malformed or undecodable response or stream | Invalid JSON, corrupt audio |

Each variant carries its original cause (`std::error::Error` source chain). Display strings are technical English for logs; user-facing messages are localisation keys chosen by the app from the variant. Human text from a provider is never shown raw.

**Shared contract suite (`deezly-provider-contract`)** — run by every provider:

1. Capability consistency: Unsupported methods return `Unsupported` and trigger zero I/O; Supported methods never return `Unsupported` for valid input.
2. Error mapping: fixture/injected 401/403 → `AuthExpired`; 429 with `Retry-After` → `RateLimited` with the delay; timeout/refused → `Network`; 404/5xx → `Unavailable`; malformed body → `InvalidContent`; source chain preserved.
3. Pagination: full walk yields each item once, ends with `next = None`; empty result; foreign cursor rejected.
4. Cancellation: dropping an in-flight call stops work promptly and leaks no task (ADR 0003).
5. Stream contract: `AudioSource` reports length and seekability; ranged reads return the requested byte count or a clean error at end of stream.
6. Fake provider: deterministic data; fault-injection hooks (`Fault::Timeout`, `Fault::RateLimit`, `Fault::AuthExpired`, `Fault::InvalidContent`) drive cases 2–5.
7. No panics on malformed identifiers or empty queries.

## Consequences

- Positive: capability-driven UI and menus; one contract crates isolates provider tests; a new provider is a crate plus a registry line (ADR 0002); the capability matrix consolidates in SPEC §6 from these values.
- Negative: one wide trait means a new capability edits all providers; the `async_trait` object loses some static dispatch (accepted, ADR 0003).
- Accepted debt: OpenSubsonic-specific concepts (server-side library root, transcoding) are not modelled now; if scheduled under D4, a new ADR extends the contract.

## Re-examination conditions

- A fourth provider cannot express its behaviour without provider-specific branches in core or UI.
- The trait exceeds roughly 20 methods or a capability needs per-item conditions not expressible as `Condition`.
- Pagination needs bidirectional or offset/limit and cursor is insufficient.
- Contract suite cannot run against a provider without real network access.

## Sources

- SPEC REQ-102–106, REQ-201, REQ-202, REQ-301, REQ-401; AGENT.md §7.A, §8.2
- `docs/research/2026-12-27-deezer-unofficial-interface.md` (surface and limits of the Deezer provider)
- `docs/research/2026-12-27-rust-dependencies.md` (`async-trait` 0.1.95, `thiserror` 2.0.24, `httpmock` 0.9.1)
