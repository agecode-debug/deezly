# deezer-probe — isolated M3 live verification probe

Isolated spike (AGENT.md R9; not a workspace member, not built by CI) for the dated
M3 live verification gate of ADR 0015. It checks the prior-art Deezer surface against
the live service with the maintainer's own paid account, under the M3-R2 protocol.

**It is not product code.** No line of this crate is compiled into Deezly. Its
observations feed `docs/verification/m3-live-check.md`,
`docs/research/2026-12-30-deezer-live-verification.md` and the compliance addendum
(`docs/compliance/deezer.md` §11).

**Status (2027-01-01):** the live gate passed with the maintainer's paid account:
the read-only run (`failures=0 findings=0 gaps=4`) and the `--allow-writes` run
(`failures=0 findings=0 gaps=2`) both ended `RESULT | PASS`; the Keychain item was
absent after each exit. The `--full-track` mode (2027-01-01) adds the complete-track
in-memory check required by M3-R1; its dated read-only live run passed on 2027-01-01
(`RESULT | PASS | failures=0 findings=0 gaps=4`; `playback.full_track | PASS` with
`full_decode=ok strict_eof=true`). Records: `docs/verification/m3-live-check.md` §7.

## Rules enforced by the probe

- ARL: read only through `KeychainCredentialStore` (service `app.deezly.music.credentials`,
  account `deezer.session_cookie`); held in memory in `Zeroizing<String>`; never printed,
  never in the transcript. After a usable credential is loaded, the Keychain item is
  deleted at exit, including Ctrl+C, and its absence is checked. An empty or non-UTF-8
  stored item is refused with exit code 2 and left for the maintainer to replace.
- Gateway session cookies: cookies returned by the gateway (such as `sid`) are kept in
  memory in `Zeroizing` strings and replayed with the ARL on authenticated calls, like
  a browser cookie jar; the ARL is never replaced by a response cookie. The bootstrap
  `deezer.getUserData` calls send `api_token=null`. Only cookie counts and presence
  booleans reach the transcript; cookie values are never printed.
- No secret in the transcript: no ARL, `api_token`, `user_token`, `license_token`,
  `track_token`, user id, e-mail, playlist/track title, signed URL, audio byte or key
  byte. The transcript contains only statuses, booleans, field names, counts,
  credential length/shape booleans, host names, short sanitized error codes, and the
  public SHA-256 fingerprint of the runtime master key.
- Key material: extracted at runtime from the public web-player bundle served by
  `www.deezer.com` / `dzcdn.net`, matched by shape and length, never persisted or
  printed; only its SHA-256 fingerprint is printed for pinning.
- Network: HTTPS only, no redirects, no cookie jar, connect timeout 5 s, total timeout
  20 s. All non-CDN calls share one token bucket (sustained 1 request/s, burst 5).
  CDN ranged GETs are sequential (one in flight), without cookie, bounded to 64 MiB.
  Every URL host is checked before use: `media.deezer.com` for the media endpoint,
  `api.deezer.com` for the public catalogue, `deezer.com` / `dzcdn.net` hosts and
  subdomains (HTTPS, default port, no userinfo) for CDN sources and public assets. A media
  endpoint or CDN source outside these lists produces a `FINDING` and stops the run;
  bundle URLs on hosts outside the asset list are skipped and, if none remains,
  recorded as a `FAIL` on `key.bundle` with the skipped host names.
- Account writes: only with `--allow-writes` (decision M3-R2). Without it the run is
  read-only and records gaps. With it the probe:
  - creates one temporary private playlist named `Deezly probe`, exercises
    `playlist.update`, `playlist.addSongs`, `playlist.getSongs`, `playlist.deleteSongs`
    and `playlist.delete` on it, checks that it is no longer listed, and reports a
    `FINDING` if it is still listed or deletion failed without confirmed absence (a
    `GAP` when delete reported ok but absence could not be read);
  - toggles one known track in favourites (`favorite_song.add` / `favorite_song.remove`)
    and restores the prior state, verifying both states through the loved-tracks list;
  - sends one `log.listen` transition report (skip after 1 s) and records that the
    server qualification threshold is not observable from one report.
  No write is retried; the favourites setter is the only extra restore attempt on a
  state mismatch, and it is idempotent. Two reads can be retried once: the initial
  authenticated `deezer.getUserData` read when Deezer answers with an anonymous user
  id after returning session cookies, and the final favourites verification read.
  Ctrl+C is honoured at the next safe boundary (at most the current request timeout):
  a started write phase always finishes its delete and restoration before stopping,
  and no new write or mutation starts after the signal.
- Never provokes HTTP 429/503; the rate-limit response shape is recorded as a `GAP`.
- `session.expiry_signal` passes only on a strong anonymous signal (HTTP 401/403, a
  zero anonymous user id, or an explicit auth error code); other non-2xx responses
  are `FAIL` and ambiguous bodies are `GAP` with the observed code.

## Prerequisites

- macOS, Rust 1.101.0 toolchain, network access to Deezer.
- A paid Deezer account whose session cookie (ARL) is available from a browser
  session you own.
- Store the ARL in the macOS Keychain through the probe's `--store-credential` mode.
  Do **not** use `/usr/bin/security add-generic-password ... -w`: on macOS its
  interactive prompt (and its stdin read) truncates the password at 128 characters,
  so a 192-character ARL is stored incomplete. The probe mode reads the ARL from
  stdin, validates exactly 192 hexadecimal characters, stores it through
  `KeychainCredentialStore`, and prints only length and boolean flags:

```sh
# From the repository root; after the read line, paste the ARL and press Enter
# (nothing is displayed).
read -rs ARL
printf '%s' "$ARL" | ./spikes/deezer-probe/target/release/deezer-probe --store-credential
unset ARL
```

Do not pass the ARL as a command-line argument, do not save it in a file, and do not
paste it in chat. The probe deletes this item at exit. If cleanup fails, it prints
the fallback command:

```sh
/usr/bin/security delete-generic-password -s app.deezly.music.credentials -a deezer.session_cookie
```

## Run

All commands below run from the repository root:

```sh
cargo test --manifest-path spikes/deezer-probe/Cargo.toml --offline          # offline, no network, no Keychain
cargo build --release --offline --manifest-path spikes/deezer-probe/Cargo.toml
./spikes/deezer-probe/target/release/deezer-probe --help

# Read-only run (no account mutation):
./spikes/deezer-probe/target/release/deezer-probe

# Read-only M3-R1 complete-track check (adds playback.full_track):
./spikes/deezer-probe/target/release/deezer-probe --full-track

# Run with the approved M3-R2 account writes:
./spikes/deezer-probe/target/release/deezer-probe --allow-writes
```

Options:

- `--track-id <id>`: known public track used for metadata, playback and favourites
  checks (default `3135556`).
- `--full-track`: after the 128 KiB prefix checks, fetch the complete track in
  sequential 256 KiB CDN ranges, bound it to 64 MiB in memory, decrypt the whole
  stream in memory and strictly decode every frame (no truncated-EOF acceptance).
  Prints `CHECK | playback.full_track | PASS | ...` with only format identifier,
  total bytes, range count, packet/sample counts and duration. Read-only. A skipped
  or failed full-track check is recorded as `FAIL | playback.full_track`, so a
  `--full-track` run that ends `RESULT | PASS` contains the complete-track check.
- `--allow-writes`: enables the bounded account writes described above.
- `--store-credential`: reads a 192-character hexadecimal ARL from stdin and stores
  it in the macOS Keychain through `KeychainCredentialStore`; exits without network
  access or Keychain deletion. Exit code 2 when the input is not 192 hex characters.
- `--help`: usage.

Exit codes: `0` when `RESULT | PASS` (gaps are allowed and listed), `1` when
`RESULT | FAIL` (at least one failed check or guardrail finding), `2` on usage or
credential errors, `130` on Ctrl+C. `--store-credential` exits `0` when the item is
stored, `1` on a Keychain error and `2` when the input is not 192 hex characters
(the item is then not stored). After a usable credential is loaded, the Keychain
item is deleted before exit, including Ctrl+C.

The run takes roughly 30–90 s because every API call passes the shared 1 request/s
bucket. Do not run other Deezer clients in parallel.

## Transcript and redaction

Each line has one of these shapes:

```text
CHECK | item | PASS/FAIL | details
FINDING | item | details
GAP | item | details
INFO | item | details
RESULT | PASS/FAIL | failures=.. findings=.. gaps=..
```

The transcript is safe to paste in chat: it should contain no ARL, token, signed URL,
user data or key byte. If a line unexpectedly shows a secret, stop and do not paste
it; report only the line name.

At the end, check the `## Cleanup` section: it must show
`CHECK | keychain.delete | PASS | item_absent_after_exit=true`. Also confirm that no
`FINDING` line appears.

If `session.user_data` fails with `authenticated=false`, check `credential.shape`:
`expected_length_ok=true` and `arl_hex=true` are required. The browser session must
also be signed in to Deezer: an anonymous visitor cookie is 192 hex characters too,
but it gives `user_id_positive=false`. If Safari shows several `arl` rows, clear the
Deezer website data, sign in again and copy the single `arl` cookie (domain
`deezer.com`, path `/`).

## ADR 0015 verification items

| ADR 0015 item | Transcript item(s) | Notes |
|---|---|---|
| Gateway methods and parameters: session and user data | `session.user_data`, `plan.paid`, `endpoint.media_url` | checks method, query parameters, cookie-only-on-authenticated-call, `USER_ID`, `OFFER_NAME`, tokens presence only, `URL_MEDIA` host/path |
| Session bootstrap and cookie replay | `credential.shape`, `session.retry`, `session.user_data` | ARL length/hex shape, in-memory gateway session cookies replayed with the ARL, one retry of the user-data read with returned cookies on an anonymous user id |
| Session-expiry signal | `session.expiry_signal` | anonymous `deezer.getUserData` without cookie compared with the authenticated call |
| Entitlement fields | `entitlement.fields`, `entitlement.values`, `entitlement.playback` | presence of `web_streaming`, `web_hq`, `web_lossless`, `license_token`, `expiration_timestamp`, `license_country`, `audio_quality_default_preset`, `too_many_devices`, `ads_audio`; values as booleans only |
| Media endpoint discovery | `endpoint.media_url` | `URL_MEDIA` must be HTTPS `media.deezer.com` with a base path (`/`, optional trailing slash) or `/v1/get_url` (optional trailing slash); the probe calls `https://media.deezer.com/v1/get_url`; any other host, port, userinfo or path is a `FINDING` and stops |
| Account library reads | `library.playlists`, `library.artists`, `library.favourites`, `library.song_data` | `deezer.pageProfile` tabs, `playlist.getSongs` on loved tracks, `song.getData` with `TRACK_TOKEN`/`FALLBACK`/`GAIN` presence; counts only |
| Public catalogue | `public.track`, `public.search` | `api.deezer.com` without cookie; unavailable is recorded as a gap, never a private fallback |
| Key location, matcher, fingerprint | `key.bundle`, `key.extraction` | explore page → `app-web*.js` on an allowed asset host → matcher matches counts → SHA-256 fingerprint of the runtime key |
| Media request and response shape | `media.get_url.<FORMAT>` | one call per entitled format (`MP3_128`, `MP3_320`, `FLAC`), only entitled formats requested; checks `media_type=FULL`, `cipher=BF_CBC_STRIPE`, returned format, sources on HTTPS `deezer.com` / `dzcdn.net` hosts, `nbf`/`exp`; refusals recorded per format |
| CDN ranged GET and headers | `cdn.range`, `cdn.seek_range` | no cookie, `Range`, `206`, `Content-Range` match, total size; seek range aligned on block 3 (`6144–12287`) |
| Decryption layout on a real track | `decrypt.layout`, `playback.full_track` (`--full-track`) | MD5-hex of track id folded with runtime key, 2 KiB blocks, every third block encrypted, fixed IV `00 01 02 03 04 05 06 07`, per-block reset; 128 KiB prefix decrypted in memory and decoded by Symphonia (counts and codec only); an unexpected EOF at the end of the truncated prefix is accepted only after audio samples were decoded. With `--full-track`, the complete stream is fetched in bounded ranges, decrypted in memory and strictly decoded to the end (complete-track evidence for M3-R1) |
| Seek alignment | `decrypt.seek_align` | aligned 6 KiB block decrypted from block index 3, compared with the same slice of the full-prefix decryption |
| Account library writes (`--allow-writes`) | `writes.playlist`, `writes.favourites` | bounded writes of M3-R2; prior state verified and restored |
| Listen report call (`--allow-writes`) | `listen.report`, `listen.threshold` | one transition report; server threshold recorded as a gap |
| Rate-limit responses | `rate_limit.responses` | always a `GAP`: not provoked under the guardrails |
| Keychain deletion | `keychain.delete` | item absent after exit, including Ctrl+C |

Without `--allow-writes`, the transcript contains the read-only gaps
(`writes.playlist`, `writes.favourites`, `listen.report`) plus the always-present
`rate_limit.responses` gap; a normal read-only run ends with `RESULT | PASS` and
exit code `0`. With `--full-track` (without `--allow-writes`), the transcript also
contains `CHECK | playback.full_track | PASS | ...`; keep this transcript for the
M3-R1 full-track evidence. A `--full-track` run may take longer because the whole
track is fetched sequentially in 256 KiB ranges (at most 64 MiB, a few hundred
requests for a lossless track).

A `FINDING` means a guardrail or allowed-surface assumption was contradicted
(host outside the allowlist, `media_type` other than `FULL`, cipher other than
`BF_CBC_STRIPE`, leftover account write). The probe stops before further writes
and the M3 gate stops for review (R3, R12).

## After the run

1. Check `RESULT` and the `## Cleanup` section.
2. Paste the full redacted transcript in the maintainer session.
3. Verify the Keychain item is gone (exit code 44 means absent):
   `/usr/bin/security find-generic-password -s app.deezly.music.credentials -a deezer.session_cookie >/dev/null; echo $?`
4. The dated results are recorded in `docs/verification/m3-live-check.md`,
   `docs/research/2026-12-30-deezer-live-verification.md` and the compliance addendum
   (`docs/compliance/deezer.md` §11); M3 continues with the Deezer provider increments.
5. The M3-R1 full-track evidence was recorded from the 2027-01-01 read-only `--full-track`
   transcript (`CHECK | playback.full_track | PASS`, `RESULT | PASS`, cleanup section) in
   `docs/verification/m3-live-check.md` §7 and `docs/verification/m3-report.md` §3.5.
