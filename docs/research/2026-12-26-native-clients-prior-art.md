# 2026-12-26 — Native Music Clients Prior Art: Spotifast and Unofficial Deezer Players

- Research date: 2026-12-26
- Question: What does "remake the Deezer app in Rust like Spotifast" mean in practice, and what do existing native clients do for playback and compliance?
- Trigger: maintainer goal clarification on 2026-12-26 (see `docs/g0/goal-clarification.md`).
- Used for: `docs/g0/goal-clarification.md` (decision D0); potential trajectory E.

## Sources

| Source | Date shown | URL |
|---|---|---|
| Spotifast — What is Spotifast | 2026-12-01 | https://spotifast.rocks/what-is-spotifast |
| Spotifast — How It Connects | 2026-12-24 | https://spotifast.rocks/how-it-connects |
| Spotifast — What Spotify Lets a Client Do | 2026-12-24 | https://spotifast.rocks/what-spotify-allows |
| Spotifast — Privacy | 2026-11-29 | https://spotifast.rocks/privacy |
| Spotifast repository trackers (secondary) | checked 2026-12-25 | https://repoworthy.com/spotifast, https://pickopensource.com/project/spotifast, https://github.com/crmne/spotifast |
| deezerd crate documentation | v0.2.0, 2026-11-18 | https://lib.rs/r/crates/deezerd |
| open_deez_nuts ADR 0002 — private Deezer API under guardrails | undated in capture | https://github.com/Popoch39/open_deez_nuts/blob/main/docs/adr/0002-private-deezer-api-under-guardrails.md |
| dzr README (CLI Deezer player, Rust) | created 2019-10-15 | https://github.com/yne/dzr |
| DeezPortal README (Rust + Tauri, Android) | undated in capture | https://github.com/ahallais/portal-deezer |
| sonora source comment (Rust Deezer client) | undated in capture | https://github.com/sonorahq/sonora/blob/main/crates/deezer/src/client.rs |
| GitHub DMCA notice from Deezer | 2021-02-10 | https://github.com/github/dmca/blob/master/2021/02/2021-02-10-deezer.md |

All sources accessed 2026-12-26.

## Findings

### Spotifast (the example cited by the maintainer)

- Native desktop Spotify client written in Rust with the egui interface toolkit and no browser engine; covers Linux, macOS, and Windows. MIT licence; latest release v0.19.0 dated 2026-12-25; about 12.6k GitHub stars per secondary trackers (2026-12-25). Not affiliated with Spotify.
- Connects in two parts:
  1. Spotify Web API through a personal Spotify app registered by the listener (Client ID entered in settings; Development Mode admits at most five accounts per app).
  2. Local playback through **librespot**, the established open-source Spotify client library. Requires Spotify Premium and a separate browser approval; the computer appears as a Spotify Connect device. An optional "Soloist" player uses Spotify's own playback implementation.
- Stores grants and playback credentials in the system credential store (Keychain on macOS); no app account, no server, no telemetry, no analytics, no advertising.
- States it does not unlock Premium, remove ads, export songs, or bypass Spotify's copy protection; Spotify can still refuse librespot playback ("audio key error").
- Uses some non-public Spotify routes through librespot and itself (playlist v2, Pathfinder feed queries, device-auth refresh, Login5 bearer), while the Web API carries catalogue, library, search, and playlists.

Key point for Deezer: Spotifast leans on **librespot**, a mature, widely used open-source implementation of Spotify's playback protocol. Deezer has no equivalent.

### Unofficial Deezer players

- No sanctioned Deezer SDK and no established librespot-like open-source playback library exists. Unofficial Rust crates and projects exist; each implements the undocumented web-player interface and stream decryption itself. The official API gives 30-second previews at best; developer registrations are closed; full playback is partner-only (`docs/compliance/deezer.md`).
- Existing open-source Deezer players (Rust and other languages) use Deezer's undocumented web-player interface with the listener's own session cookie (`arl`):
  - private gateway `https://deezer.com/ajax/gw-light.php` (sign-in, account, playlists, favourites, Mix/Flow, listen reporting);
  - encrypted media URLs from `https://media.deezer.com/v1/get_url`;
  - Blowfish/MD5 decryption of the audio stream in memory.
  - The public `api.deezer.com` is still used where possible for catalogue data.
- Examples:
  - **deezerd** 0.2.0 (Rust, Apache-2.0, 2026-11-18): headless daemon; public and private APIs, ARL auth, Blowfish/MD5 decryption; audio and metadata kept in memory only; own account; one account per daemon; listen reports sent to Deezer; README states third-party clients are "not an explicitly sanctioned surface", refers to Deezer consumer terms on protective measures and account suspension, and links Deezer's 2021 DMCA notice.
  - **open_deez_nuts** ADR 0002: states the private API route is "outside Deezer's developer terms", that Deezer can break or block it at any time, and that the legal status of decrypting the streams is not settled. Guardrails: decryption key never in the repository (fetched at runtime from Deezer's web player and checked against a fingerprint, or supplied by the listener), no audio written to disk, every listen reported to Deezer, rate-limited requests, paying accounts only.
  - **dzr** (CLI player): README notes "No private deezer key in the source (auto-extracted from web player, also for legal reasons)" and playback "without storing/caching on your machine for legal reasons".
  - **DeezPortal** (Rust + Tauri): README warns "It uses the same undocumented calls as Deezer's web player, which can change at any time. It plays what your own subscription gives you, nothing more: no downloads, no ad skipping. Use it at your own risk."
  - **sonora** (Rust): code comments describe the same two-API split (public `api.deezer.com` + web gateway `gw-light.php` + `media.deezer.com/v1/get_url`).
- Enforcement evidence: on 2021-02-10, Deezer's Legal & Business Affairs department sent GitHub a DMCA notice against Deezer download/ripping repositories (DeezLoader, deemix-gui, DeezLoader-Reborn, DeezloaderRemix, SMLoader, deezer-grabber-server, dzp, RedSea, and others). The notice describes "private encryption keys retrieved maliciously to bypass Deezer's security measures to unlawfully download its music catalogue" and circumvention of effective technological measures. The targets were download tools, not streaming-only players; no takedown of a streaming-only Deezer player was found.

## Impact

1. "Like Spotifast" for Deezer means: unofficial native Rust client, listener's own paid Deezer account, full catalogue playback, credentials in Keychain, no telemetry, no server, clear non-affiliation notice, and documented guardrails.
2. Unlike Spotify, Deezer has no librespot-like library. Playback requires Deezer's undocumented web-player interface and stream decryption. That conflicts with Deezer's developer terms (§III.3 sound recordings only through the widget, §III.5 no on-demand streaming, §III.10 no reverse engineering, §V no DRM circumvention) and with AGENT.md R4 and §7.C. It is a governance decision for the maintainer (amendment of AGENT.md), not a technical detail.
3. Accepted risks if that route is chosen: account suspension, legal uncertainty about stream decryption, takedown or legal request against a public repository, and breakage whenever Deezer changes its private API.
4. Guardrails from prior art give a baseline: session cookie in the macOS Keychain only; no key, credential, or secret in the repository; runtime key retrieval from Deezer's own web player; no audio written to disk; no download or export feature; listen reporting preserved; rate limiting; paid accounts only; neutral product name and prominent unofficial notice.

## Not verified

- Whether Deezer has taken action against streaming-only third-party players (none found; the 2021 notice targets download tools).
- Spotifast star count and release details beyond secondary trackers and search excerpts.
- The current working state of any undocumented Deezer endpoint on 2026-12-26: no live test was performed and none is planned at this stage.
- Licences of sonora and DeezPortal.
- Deezer consumer terms article numbers quoted by deezerd (not read directly in this session).
