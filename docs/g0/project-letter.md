# Project Letter — Deezly

- Date: 2026-12-26 (revised after maintainer decision D0)
- Status: Draft for G0 validation (AGENT.md §12, item 1)
- Author: Deezly engineering agent
- Decision owner: Maintainer

## Problem

Deezly is a native remake of the Deezer desktop client for macOS, written in Rust. The project starts from a design position: a native macOS client can be lighter, faster to open, and better integrated with macOS than a web-technology desktop client, as Spotifast demonstrates for Spotify.

The official Deezer API cannot support a full client: it serves 30-second previews at best, developer registrations are closed, and full playback requires a partner agreement (verified 2026-12-26, `docs/compliance/deezer.md`). Like other third-party Deezer clients, Deezly therefore plays the listener's own Deezer catalogue through Deezer's undocumented web-player interface, with the listener's own paid account: session cookie in the macOS Keychain, stream URLs retrieved, audio decrypted in memory. Deezer's terms forbid this. The maintainer accepted the risk knowingly on 2026-12-26 (decision D0, `docs/g0/goal-clarification.md`), and AGENT.md R4 and §7.C were amended the same day with guardrails. Legal sources (local library, OpenSubsonic/Subsonic) remain as secondary providers so the app stays useful if Deezer changes its interface.

## Target audience

- Deezer subscribers on macOS who want a fast, accessible, keyboard-friendly native client.
- Users who also listen to their own library (local files or a self-hosted OpenSubsonic/Subsonic server).
- Technical readers and maintainers who judge the repository as an engineering showcase: explicit decision and risks, sources, traceable requirements, tests, CI, and measured budgets.

## What success looks like

1. A native macOS application in Rust that signs in with the listener's own paid Deezer account and plays full tracks from the catalogue, search, playlists, and favourites.
2. Guardrails enforced: session cookie only in the Keychain; no secret or key in the repository; decryption key obtained at runtime from Deezer's web player; audio only in memory; no download or export; listen reports sent to Deezer; conservative rate limiting; paid accounts only; visible unofficial notice; neutral public name.
3. Local library and OpenSubsonic available through the same provider contract as fallback sources.
4. Automated checks (format, lint, tests, documentation, license and vulnerability audit, secret scan) and dated manual verification records archived in `docs/verification/`; no real credentials and no real network in CI.
5. A public repository that a demanding external reader can follow without the authors: clear README, ADRs with evidence, real captures only, and an honest status that states the unofficial nature and its risks.

## Non-goals

- No download, export, or ripping; no audio written to disk; no local copies of streamed content.
- No ad skipping, no audio quality above subscription entitlement, no free-account circumvention.
- No telemetry, advertising, remote error reporting by default, own accounts, or server component; no revenue model.
- No Windows, Linux, or mobile targets in v1; no cloud backend.
- No Deezer affiliation, Deezer logo, or brand misuse; neutral name before any public announcement.
- No circumvention beyond the single dated Deezer exception (AGENT.md R4); for every other provider, only capabilities authorised by its terms in writing.
- No lyrics scraping and no social features in v1.

## Constraint that shapes scope

Unofficial status and legal risk: Deezer's terms forbid reverse engineering, on-demand streaming, and DRM circumvention; in 2021 Deezer sent GitHub a DMCA notice against Deezer download tools. A public repository that implements stream decryption could attract legal requests or takedowns beyond account suspension. Legal advice is recommended before any public release, and the repository should stay private until then. Update (2026-12-27): the maintainer decided to make the repository public without prior legal advice; ADR 0016 records the accepted risk and its opening conditions. Decision and guardrails: `docs/g0/goal-clarification.md`.
