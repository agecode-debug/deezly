# 2026-12-26 — Deezer Developer Terms, API Status and Playback Capabilities

- Research date: 2026-12-26
- Question: What do Deezer's primary sources say, as of 2026-12-26, about developer access, API terms, playback capabilities, authentication, quotas, and the status of the developer platform and public API? Used for the G0 compliance analysis (`docs/compliance/deezer.md`) and the G0 decision dossier (`docs/g0/decision.md`).
- Method: direct reading of Deezer pages on 2026-12-26; targeted web research on community and secondary sources. Quotes are verbatim from the cited page where the page was read directly.

## Sources

| Source | Date shown | URL |
|---|---|---|
| Terms of Use of Deezer for Developers | Last updated 2026-10-27 | https://developers.deezer.com/termsofuse |
| Developer guidelines | No date shown | https://developers.deezer.com/guidelines |
| Logo guidelines | No date shown | https://developers.deezer.com/guidelines/logo |
| Deezer FAQs For Developers | Updated 2025-05-14 | https://support.deezer.com/hc/en-gb/articles/360011538897-Deezer-FAQs-For-Developers |
| Community Manager reply, Dec 19 2026 | 2026-12-19 | https://en.deezercommunity.com/features-feedback-44/permission-to-use-deezer-30-second-previews-in-a-music-quiz-game-app-not-video-83699 |
| Community Manager reply, Nov 30 2026 (secondary extraction) | 2026-11-30 | https://en.deezercommunity.com/features-feedback-44/request-for-permission-to-use-the-deezer-api-for-a-commercial-web-application-83619 |
| Community Manager reply, Oct 19 2025 (secondary extraction) | 2025-10-19 | https://en.deezercommunity.com/features-feedback-44/api-auth-impossible-80857 |
| GitHub kellnerd/harmony#299 (secondary) | 2026-12-21 | https://github.com/kellnerd/harmony/issues/299 |
| Reddit u/DeezerOfficial reply (secondary) | Undated in capture | https://www.reddit.com/r/deezer/comments/1yprj8v/ |
| Reference pages `/api`, `/api/oauth`, `/api/permissions` | Login-gated | https://developers.deezer.com/api |

## Findings

### 1. Terms of use (S1, last updated 2026-10-27)

- Access: "reserved to Developers who have been expressly selected and approved by DEEZER" (§I); applications are reviewed "at its sole discretion" with no obligation to grant access or process within a timeframe (§II(b)).
- Scope: "limited, personal, non-exclusive, non-transferable and revocable right" (§II(d)); use "limited to the private, personal and non-commercial purpose(s) described and approved" (§III.1). No revenue directly or indirectly.
- Restrictions (§III, unless "expressly agreed in writing"): no combination with visual or audiovisual content (§III.2); sound recordings, excerpts or full length, "only authorised through the Deezer Widget" (§III.3); no Content database and no local copies (§III.4); no on-demand streaming service (§III.5); no games or separate businesses based on recordings (§III.6); no radio webcasting (§III.7); no AI training/use and no text or data mining (§III.8); no endorsement (§III.9); no modification, disassembly, decompilation, derivative work, reverse engineering, or circumvention of limits (§III.10); inform users of the conditions of use (§III.11).
- Credentials: must remain strictly confidential, not shared or transferred (§II(c)).
- Branding: Trademark Guidelines at https://deezerbrand.com/ form part of the Terms (§II(f)); Deezer owns the DEEZER trademarks (§VI).
- DRM: no circumvention of technical protection measures (§V).
- Changes: Terms bind from publication of the latest version; Deezer may modify or discontinue the Services at any time (§I, §VIII).
- Content categories listed: Album, Artist, Comment, Editorial, Playlist, Radio, Search, Track and User data (§II(d)).

### 2. Developer guidelines (S2)

- Content access table: Mixes — API: 30 s extract; Plugins: full track, unlimited. Music on Demand — API: 30 s extract for unlogged and freemium; API/Plugins: full track and unlimited for Premium.
- Platform table footnote: "Full data access, but no audio streaming available except 30s extracts."
- Streaming URL privacy: "Except for 30s. extracts mp3s, full-length tracks URLs must never be accessible to the end-user from your application."
- Local storage: "Local Storage/Offline Storage of audio data is strictly forbidden."
- Required features for a full Deezer-enabled application: My Music (playlists, albums), Mixes, Search.
- Conflicting official content: S2 still lists Android and iOS Native SDKs, while S4 (2025-05-14) says the Native SDK "has been deprecated and Deezer no longer supports it". S2 has no date.

### 3. Support FAQ (S4, updated 2025-05-14)

- Previews: "Why am I getting only 30 second previews via the API despite having a Premium account? Because of legal reasons, we can't provide you with the audio file directly from our API. You will have to use our SDKs in this case."
- Partnerships: "There is no paid API, but if you'd like to partner with Deezer, you can contact us with this form." "Can my third-party app be whitelisted to avoid API limitations? This is not possible, unless there is a commercial agreement."
- OAuth: login URL `https://connect.deezer.com/oauth/auth.php?app_id=YOUR_APP_ID&redirect_uri=YOUR_REDIRECT_URI&perms=basic_access,email`; "Do you plan to improve OAuth2 support? No, this improvement is not planned."; multiple redirect URIs not planned.
- Quotas: "there is no limitation on data in the API, but there is a query quota", linking to the login-gated `/api/oauth` page.
- Caching: storing artist and track names locally without audio is allowed; storing Deezer images as cache is not allowed.
- Search example without token: `https://api.deezer.com/search?q=eminem&order=DURATION_DESC`.

### 4. Platform and registration status

- 2025-10-19, Deezer Community Manager (S5, secondary extraction): new API access creation for private individuals was disabled because of "too many abuses and misappropriations".
- 2026-11-30, Deezer Community Manager (S7, secondary extraction): "Deezer is currently not accepting new application registrations for API access."
- 2026-12-19, Deezer Community Manager (S6, read directly): "Deezer is currently reviewing the timeline and future approach regarding access to its developer platform and public API. Should any changes be planned, we will share further information with the developer community. The change does not affect the regular Deezer service for listeners."
- The `developers.deezer.com/myapps` banner ("We're not accepting new application creation at this time…") is reported by harmony#299 but was not displayed to an anonymous reader.
- Unverified claim: harmony#299 (2026-12-21) and several third-party posts state that Deezer will shut down `developers.deezer.com` and unauthenticated `api.deezer.com` access in January 2027. No Deezer announcement, status-page entry, or archive copy with that date was found. The live Dec 19 reply contains neither a date nor the word shutdown. A community thread asking for the date had no reply on 2026-12-26.
- No formal Deezer press release or newsroom post about a developer API closure was found.

### 5. Technical facts and gaps

- Base API: `https://api.deezer.com`, REST/JSON (JSONP for CORS), endpoints documented publicly include `/search`, `/track/…`, `/album/…`, `/artist/…`, `/playlist/…`, `/user/me`, `/chart`, `/genre`, `/editorial`, `/radio`; secondary tests on 2026-12-21 report unauthenticated reads still working and `/user/me` requiring a token.
- Preview files: secondary sources report 30 s MP3 (128 kbps) on a preview CDN. Not verified from a primary page beyond the 30 s statements above.
- Quota number: not published on accessible Deezer pages; community reports 50 requests per 5 seconds per IP. Not verified.
- OAuth scopes: only `basic_access`, `email` and `manage_library` are visible in accessible primary sources. The full scope list is login-gated.
- PKCE / public clients: no mention found in accessible Deezer sources; `/api/oauth` is login-gated.
- Rate limit headers: not documented in accessible sources.

## Impact

1. The compliance analysis classifies 30 s preview playback as **Uncertain** (Terms §III.3 conflict with Guidelines/FAQ) and full playback as **Forbidden without written agreement**.
2. The Deezer provider is optional in the product and disabled by default; authority to enable it is an approved developer account, and preview/full playback need written confirmation.
3. Unauthenticated `api.deezer.com` must not be a dependency of the product; its claimed January 2027 shutdown is unconfirmed but the registration closure alone blocks a new approved app.
4. The G0 decision dossier treats legal playback sources (local library, self-hosted servers, openly licensed streaming APIs) as the base, and Deezer playback as a conditional upside.

## Not verified

- Any January 2027 shutdown date or scope.
- The `/myapps` banner text, the full API reference, the complete OAuth scope list, PKCE support, numeric quotas, and any partner SDK documentation.
- The exact wording of the 2025-10-19 and 2026-11-30 community replies beyond the extracted quotes (the pages were read through secondary extraction, not opened directly).
