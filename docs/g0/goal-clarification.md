# G0 Addendum — Goal Clarification: Native Deezer Client

- Date: 2026-12-26
- Status: Decided — 2026-12-26: maintainer chose Option 2 (amend AGENT.md; unofficial Deezer client under guardrails). Decision record and applied actions in §8.
- Related: `docs/g0/decision.md`, `docs/compliance/deezer.md`, `docs/research/2026-12-26-native-clients-prior-art.md`
- Author: agent. Decision owner: maintainer.

## 1. What changed

After reviewing Phase 0, the maintainer clarified the goal on 2026-12-26 (original: « Le but c'était de refaire l'papli deezer en rust hein, comme spotifast par exemple »): remake the Deezer desktop app in Rust, like Spotifast does for Spotify.

The Phase 0 recommendation (trajectory D) treated legal sources as the playback base and Deezer as metadata only. It followed AGENT.md R4 and §7.C. It does not meet the clarified goal: playing the Deezer catalogue in a native Rust client.

## 2. Problem (verified facts and sources)

- To play full Deezer tracks for a subscriber, a third-party client must use Deezer's undocumented web-player interface with the user's session cookie (`arl`), fetch encrypted stream URLs, and decrypt the streams in memory. The official API provides 30-second previews at best and registrations are closed (`docs/compliance/deezer.md`, `docs/research/2026-12-26-native-clients-prior-art.md`).
- Deezer's developer terms forbid sound recordings outside the widget, on-demand streaming applications, local copies, reverse engineering, and DRM circumvention (§III.3, §III.5, §III.10, §V). On 2021-02-10 Deezer filed a GitHub DMCA notice against tools it described as using keys to bypass its security measures to download music; the targets were download tools, not streaming-only players.
- AGENT.md R4 forbids bypassing terms of use, technical protection measures, or access limitations, and forbids private endpoints, keys extracted or obtained by reverse engineering. AGENT.md §7.C says non-authorised capabilities are not implemented "ni par endpoint privé, ni par extraction de clé, ni par tout autre contournement", and asks the agent to propose a fallback trajectory at G0 (this was trajectory D).
- Spotifast (the cited example) is a native Rust Spotify client: the listener's own Spotify app for the Web API, librespot for local playback with Spotify Premium, credentials in the system keychain (Keychain on macOS), no telemetry or server, unofficial. Deezer has no equivalent of librespot; existing Deezer players implement the undocumented API and decryption themselves (dzr, deezerd, open_deez_nuts, DeezPortal, sonora).

The clarified goal conflicts with AGENT.md R4 and §7.C. Per AGENT.md §11 and R12, the agent stops and asks. Nothing is bypassed in silence, AGENT.md is not modified, and no product code is written.

## 3. Options

### Option 1 — Keep AGENT.md as is (compliant scope, no Deezer playback)

- Content: trajectory D of `docs/g0/decision.md`: local library, OpenSubsonic/Subsonic, Audius after G1 verification; Deezer metadata only if an approved developer account exists.
- Consequence: a full-featured native Rust music client, but not a Deezer client. The clarified goal is not met.
- Cost and risk: as trajectory D.

### Option 2 — Amend AGENT.md: unofficial Deezer client first (recommended if the goal is confirmed)

- Content: R4 and §7.C are amended (proposed text in §5) to allow, for the Deezer provider only, the undocumented web-player interface with the listener's own account, under written guardrails. The product becomes a native Rust Deezer client comparable to Spotifast: catalogue, search, playlists, favourites, full-track playback for the user's own subscription, native macOS interface, Keychain, no telemetry. Legal sources (local library, OpenSubsonic) remain as secondary providers to keep the multi-provider design and a working app if Deezer changes its interface.
- Cost: medium to high: private API mapping, ARL login flow, stream decryption, playback engine, maintenance when Deezer changes its endpoints.
- Risks, accepted knowingly: outside Deezer's developer terms, and — in Deezer's reading — outside its consumer terms (reverse engineering, protective measures, on-demand streaming); account suspension risk; legal status of stream decryption not settled (stated by open_deez_nuts ADR 0002); takedown or legal request risk for a public repository (Deezer's 2021 DMCA notice targeted download tools); breakage at any time. As a public engineering showcase, the repository must state the decision and its risks plainly: a reader may also judge it as circumventing a provider's rules. The 2021 notice invokes circumvention of effective technological measures; a public repository implementing stream decryption could attract legal requests or takedowns beyond account suspension. Legal advice is recommended before any public release, and the repository should stay private until then.
- Showcase value: high: real streaming client in Rust, audio pipeline, private API layer with tests and guardrails, native macOS integration.
- Utility: high for Deezer subscribers.

### Option 3 — Official partner route only (trajectory B)

- Content: keep AGENT.md; request a Deezer partnership for full playback; in the meantime build on legal sources.
- Consequence: compliant, but the timeline and outcome depend on Deezer. Does not meet the goal in the short term.

## 4. Recommendation

If the maintainer confirms the clarified goal, adopt **Option 2** and amend AGENT.md with the proposal in §5. If AGENT.md must stay unchanged, Option 1 is the only consistent alternative and the project goal must be rewritten as a provider-agnostic client, not a Deezer remake. Option 3 remains an upgrade path if a partnership is granted.

Proposed guardrails for Option 2 (from prior art):

1. No secret, session token, or decryption key committed to the repository. The ARL/session cookie is stored only in the macOS Keychain, never logged; the decryption key is obtained at runtime from Deezer's own web player and never hard-coded or stored.
2. No audio written to disk and no download or export feature; audio stays in memory only for playback.
3. Listen reports sent to Deezer as the web player does; rate limits respected; no catalogue scraping beyond what the interface needs.
4. Paid Deezer accounts only (as in prior art): playback limited to what the user's subscription entitles (no ad skipping, no quality above entitlement).
5. Prominent "unofficial, not affiliated with Deezer" notice; neutral product name before public release.
6. Private interface surface kept minimal; public API used where possible for catalogue data.
7. `docs/compliance/deezer.md` records these capabilities as "Forbidden by Deezer terms — accepted risk by maintainer decision", with the dated decision; re-verified when terms or endpoints change.

## 5. Proposed AGENT.md amendment (draft text; applied only after maintainer approval)

§1 Mission, append:

> Le produit est un client **non officiel** : pour la lecture, il s'appuie sur l'interface web non documentée du lecteur Deezer avec le compte de l'utilisateur, ce que les conditions Deezer n'autorisent pas. Ce choix est assumé par le mainteneur et documenté dans `docs/g0/goal-clarification.md`.

R4, replacement:

> **R4.** Aucun contournement des conditions d'utilisation, des mesures techniques de protection ou des limitations d'accès d'un fournisseur, sauf l'exception encadrée du fournisseur Deezer ci-dessous. Aucune clé ni endpoint privé obtenu par extraction, scraping de compte ou ingénierie inverse n'est embarqué dans le dépôt. **Exception Deezer** : le fournisseur Deezer peut utiliser l'interface web non documentée du lecteur Deezer avec le compte payant de l'utilisateur (cookie de session dans le trousseau macOS, clé de déchiffrement obtenue à l'exécution depuis le lecteur web Deezer, jamais codée en dur ni stockée dans le dépôt, aucun audio écrit sur disque, aucun téléchargement ni export, rapports d'écoute envoyés à Deezer, requêtes limitées). Décision du mainteneur datée dans `docs/g0/goal-clarification.md` ; garde-fous détaillés dans `SPEC.md`.

§7.C, last bullet, replacement:

> - Capacités non autorisées ou instables : pour tout fournisseur autre que Deezer, non implémentées, ni par endpoint privé, ni par extraction de clé, ni par tout autre contournement. Pour Deezer, l'interface web non documentée est utilisée dans le seul cadre de l'exception R4 et des garde-fous de `SPEC.md` ; toute capacité hors de ce cadre est déclarée « non supporté ». Le produit reste utile et cohérent sans ces capacités (fournisseurs légaux de repli : bibliothèque locale, OpenSubsonic).

## 6. Impact on Phase 0 deliverables if Option 2 is approved

Dated updates required after approval (none applied before):

- `docs/g0/project-letter.md`: goal and success criteria become a native Deezer client; non-goals adjusted for the Deezer provider under guardrails.
- `SPEC.md` 0.1 to 0.2: Deezer unofficial provider capabilities (full playback, library, search, playlists, favourites) in the matrix; new REQs for guardrails, listen reporting, and the unofficial notice; N2 and N7 wording.
- `ROADMAP.md`: M3 becomes the Deezer provider; local library and OpenSubsonic become secondary providers; M4 audio playback and system integration.
- `docs/compliance/deezer.md`: new section "Undocumented web-player interface — forbidden by Deezer terms, accepted risk by maintainer decision", dated; capabilities stay classified Forbidden with the decision reference.
- `docs/g0/decision.md`: complete trajectory E (cost, risks, showcase value, re-examination conditions) and revise the recommendation; §8 currently holds a pointer only.
- `docs/g0/report.md`: revalidate G0 with the new trajectory.
- Phase 1 ADR plan: add an ADR on the unofficial Deezer provider (interface surface, ARL authentication, key retrieval, guardrails, tests, legal notice).

## 7. What is required from the maintainer

An explicit choice among Option 1, Option 2, and Option 3 (decision D0 in `docs/g0/report.md`). For Option 2: written approval to amend AGENT.md (§1, R4, §7.C) and confirmation of the guardrails, including paid accounts only and a neutral public name. No product code before that decision, the updated G0 validation, and then G1.

## 8. Decision record (2026-12-26)

- Maintainer answer to decision D0: **Option 2** — « Amender AGENT.md : client Deezer non officiel » (written approval through the decision prompt on 2026-12-26). The guardrails in §3–§4 are accepted, including paid accounts only and a neutral public name before public release.
- Applied the same day:
  - `AGENT.md` amended: header note, §1 mission (unofficial client), R4 (Deezer exception and guardrails), §7.C last bullet.
  - `SPEC.md` 0.1.1: objectives, non-objectives, REQ-203, REQ-205, REQ-206 to REQ-211 (new), REQ-502, capability matrix, compliance section.
  - `ROADMAP.md` 0.1.1: M3 is now the Deezer provider first with the local library as secondary provider; M5 includes the unofficial notice and neutral-name check.
  - `docs/compliance/deezer.md`: §3.1 accepted-risk classifications and §6 rules revised, dated.
  - `docs/g0/project-letter.md`, `docs/g0/decision.md` §8, `docs/g0/report.md`, `STATE.md`, `CHANGELOG.md` updated.
- Remaining before execution: decisions D1–D5 in `docs/g0/report.md`, G0 validation, then Phase 1 (G1). No product code before G1 validation.

Update (2026-12-27): the maintainer decided to make the repository public without prior legal advice; this supersedes the statement in §3 that legal advice is recommended before any public release and that the repository should stay private until then (ADR 0016; `docs/g0/report.md` §8).
