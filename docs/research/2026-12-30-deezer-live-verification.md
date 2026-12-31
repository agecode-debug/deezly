# 2026-12-30 — Deezer Live Verification: Protocol Facts from a Paid Account

- Research date: 2026-12-30 (planned gate); live observations: 2026-12-31
- Question: Which gateway, media, CDN, key-extraction, decryption, account-write and listen-report behaviours does the live Deezer service show with a paid account, and do they match ADR 0015's guardrails and prior art?
- Used for: ADR 0015 verification items, M3 increment 3 (live gate), M3 increments 4–5 (provider and playback path), `docs/compliance/deezer.md` §11, `docs/verification/m3-live-check.md`
- Method: the maintainer ran the isolated probe `spikes/deezer-probe/` (release binary from `main` at `ff24144`) in their own terminal on the reference Mac with their own paid account under decision M3-R2: first read-only, then `--allow-writes`. The redacted terminal transcripts were pasted into the maintainer session; the agent sent no live request, used no credential, and holds no secret. Primary source for the findings below: those transcripts and the dated record `docs/verification/m3-live-check.md` (2026-12-31); prior art is secondary and was used only to design the checks.
- Rule: R2, R3, R5, R6. No ARL, token, signed URL, user id, e-mail, title, audio byte or key byte is reproduced here; only host names, booleans, counts, statuses, field names, sanitized error labels and the public SHA-256 fingerprint of the runtime key appear.

## 1. Environment

| Item | Value |
|---|---|
| Machine | Mac17,3 (Apple M5, 24 GB RAM), arm64 — reference Mac |
| macOS | 27.2.1 (26B131) |
| Probe | `spikes/deezer-probe/` at `ff24144` (PR #26), release build; 36 offline tests |
| Account | paid Deezer account owned by the maintainer; public track id `3135556` |
| Runs | 2026-12-31: read-only (`allow_writes=false`), then `--allow-writes` (`allow_writes=true`) |
| Result | both `RESULT | PASS`; read-only `failures=0 findings=0 gaps=4`; writes run `failures=0 findings=0 gaps=2` |

## 2. Verified protocol facts

### 2.1 Hosts and endpoint surface

- **Gateway** `https://www.deezer.com/ajax/gw-light.php` worked for `deezer.getUserData`, `deezer.pageProfile` (tabs `playlists` and `artists`), `playlist.getSongs` on the loved-tracks playlist, `song.getData`, `playlist.create`, `playlist.update`, `playlist.addSongs`, `playlist.getSongs`, `playlist.deleteSongs`, `playlist.delete`, `favorite_song.add`, `favorite_song.remove` and `log.listen`.
- **Session bootstrap**: the anonymous and authenticated `deezer.getUserData` calls sent `api_token=null`. Authenticated calls sent the ARL cookie plus gateway session cookies returned by the gateway (`sid` replayed from memory), like a browser cookie jar (probe change in PR #22); the ARL is never replaced by response cookies.
- **Media endpoint** `https://media.deezer.com/v1/get_url` returned grants for `MP3_128`, `MP3_320` and `FLAC` with the JSON body containing `license_token`, one `FULL` media entry and the track token.
- **`URL_MEDIA`** in `deezer.getUserData` is the HTTPS base `https://media.deezer.com` (`url_media_path_kind=base`), not the full `/v1/get_url` endpoint. The probe keeps calling the fixed endpoint after validating the base host/scheme/path.
- **Public catalogue** `https://api.deezer.com` answered without cookies: track object HTTP 200 with matching id and a title, search HTTP 200 with a `data` array (limit 1 returned 1 item).
- **Web-player bundle** was referenced from the explore page and served over HTTPS by `cdn-files.dzcdn.net` (4,004,900 bytes); the runtime matcher found one candidate (`candidate_index=1`, `candidates=1`, `skipped_outside_hosts=0`).
- **CDN**: signed source hosts were HTTPS `dzcdn.net` subdomains — `cdnt-stream.dzcdn.net` in the read-only run and `f-cdnt-stream.dzcdn.net` in the `--allow-writes` run. The probe's allowlist accepts HTTPS `deezer.com` and `dzcdn.net` hosts/subdomains on the default port with no userinfo; other hosts/ports/userinfo are rejected as a `FINDING`.

### 2.2 Session, plan and entitlement

- **Credential shape**: ARL length 192, hexadecimal (`expected_length_ok=true`, `arl_hex=true`), stored and loaded through `KeychainCredentialStore` (service `app.deezly.music.credentials`, account `deezer.session_cookie`). It was deleted and found absent after each run.
- **Authenticated user data**: `USER_ID` positive, `checkForm` present, loved-tracks id present, `URL_MEDIA` present, `USER_TOKEN` not present in the response (`user_token_present=false`).
- **Expiry signal**: the anonymous `deezer.getUserData` call returned no error envelope, no auth error code (`anonymous_error_code=none`, `anonymous_error_kind=none`) and an anonymous user id equal to zero (`anonymous_user_id_zero=true`); the authenticated call returned a positive user id. Live observation therefore uses the zero anonymous user id as the anonymous/expired signal; an explicit HTTP 401/403 or auth-error body was not observed live.
- **Plan**: `OFFER_NAME` classified as paid (`offer_class=paid`, `offer_name_present=true`).
- **Entitlement fields**: all nine checked fields were present: `web_streaming`, `web_hq`, `web_lossless`, `license_token`, `expiration_timestamp`, `license_country`, `audio_quality_default_preset`, `too_many_devices`, `ads_audio`. Values (booleans only): `web_streaming=true`, `web_hq=true`, `web_lossless=true`, `ads_audio=false`, `too_many_devices=false`, `license_expiry_future=true`.

### 2.3 Account library reads and bounded writes

- **Reads**: `deezer.pageProfile` playlists tab returned a `data` array with 2 entries; artists tab returned a `data` array with 11 entries. `playlist.getSongs` on the loved-tracks list returned a `data` array with 119 items and parsed track ids. `song.getData` returned `TRACK_TOKEN` present, no `FALLBACK` (`fallback_present=false`), and `GAIN` present.
- **Playlist write round trip** (`--allow-writes` only): `playlist.create` (private temporary playlist "Deezly probe"), `playlist.update`, `playlist.addSongs`, `playlist.getSongs` (read 1 track and confirmed the known track), `playlist.deleteSongs`, `playlist.delete`, and absence from the account playlist list after deletion — all passed.
- **Favourite write round trip** (`--allow-writes` only): prior favourite state false; `favorite_song.add` returned ok and the loved-tracks list matched; `favorite_song.remove` returned ok and the prior state was restored — passed.
- **Listen report** (`--allow-writes` only): one `log.listen` transition (`transition=skip`, `format=FLAC`, `timestamp_offset_s=1`) returned no error (`error_present=false`). The server-side qualification threshold was not observable from one transition report.

### 2.4 Media grants, CDN and ranges

- **Grants**: each of `MP3_128`, `MP3_320` and `FLAC` returned `media_type=FULL`, `cipher=BF_CBC_STRIPE`, the same format as requested (`format_matches=true`), 2 sources, `nbf` present and allowing now (`nbf_allows_now=true`), and `exp` present and in the future (`expires_future=true`).
- **Ranged GET**: first prefix request (bytes `0–131071`, 128 KiB) returned HTTP 206 with a matching `Content-Range` (`range_matches=true`), `total_bytes=25275843`, `received_bytes=131072`, without cookies (`cookie_sent=false`). The seek request for bytes `6144–12287` returned HTTP 206 with a matching range and `received_bytes=6144`, without cookies. Both CDN requests used the same `dzcdn.net` host as the granted sources for that run.

### 2.5 Runtime key and decryption

- **Key extraction**: one candidate matched in the `cdn-files.dzcdn.net` bundle, both interleaved halves matched (`first_half_matches=1`, `second_half_matches=1`). Public fingerprint for pinning: `344c298a78853048c64a104b5265badf0fbe6fdab047670bb5889bf742cbdaf0`. The key value itself was never printed, logged or written; only the fingerprint appears.
- **Decryption layout**: decrypted 128 KiB prefix with 2,048-byte blocks, one encrypted block every three blocks, IV `00 01 02 03 04 05 06 07`, cipher reset per block, track key derived from the MD5 hex of the track id folded with the runtime key. The aligned block-3 seek range (`6144–12287`, stripe boundary at 6,144, block index 3, no dropped prefix) decrypted to the same 6,144 bytes as the full-prefix decryption (`equal=true`).
- **Valid audio bytes**: the decrypted 128 KiB FLAC prefix was decoded in memory by Symphonia for 28 packets, 229,376 samples, 44,100 Hz, 2 channels, 2.60 s (`codec=AudioCodecId8192`, `format_hint=flac`). The bounded prefix ends with an expected truncated EOF after decoded samples (`prefix_truncated_eof=true`); the probe accepts that EOF only with an explicit policy and fails on zero samples or strict mode. Complete-track decryption was not performed by the probe; it belongs to the provider playback path (M3 increment 5, M3-R1; sound output at M4).

## 3. Differences from prior art and corrections

- `URL_MEDIA` is a base URL (`https://media.deezer.com`), not the full `/v1/get_url` endpoint; prior art made the same assumption by using a default base and a fixed endpoint.
- Signed CDN sources use hosts under `dzcdn.net` (observed `cdnt-stream.dzcdn.net` and `f-cdnt-stream.dzcdn.net`), not `deezer.com`; the probe allowlist was corrected to HTTPS `deezer.com`/`dzcdn.net` hosts and subdomains.
- The gateway requires session cookies returned during `deezer.getUserData` to be replayed with the ARL on authenticated calls, like a browser cookie jar; the ARL itself is never replaced by response cookies.
- A 192-character ARL cannot be stored with `/usr/bin/security add-generic-password ... -w` on this macOS version because its password input is truncated at 128 bytes; the probe reads the value from stdin and stores it through `KeychainCredentialStore` (`--store-credential`).
- A bounded FLAC prefix from a larger track ends with an unexpected EOF in Symphonia after valid packets; the probe's decode check treats this as prefix end only with `EofPolicy::AcceptTruncatedPrefix` and requires decoded samples.
- No guardrail contradiction was found: all called endpoints are inside the ADR 0015 allowed surface, no other gateway method or host was used, the ARL stayed in the Keychain/in-memory path, no secret or signed URL appeared in the transcript, and account writes were restored and confirmed.

## 4. Not verified and open points

- **Listen qualification threshold**: one transition report returned no error, but the server-side threshold and duration rule are not observable from one report; listener-side triggering is designed at increment 5 and re-verified with the M4 audio buffers.
- **Rate-limit responses**: HTTP 429/503 and `Retry-After` were not provoked (guardrail), so their live response shape and retry behaviour remain unverified live; provider fault tests cover them synthetically.
- **Free plan and entitlement refusals**: run with a paid account only; free/ineligible refusal is tested synthetically at increment 4.
- **Explicit expired-session errors**: only the anonymous zero-user-id signal was observed live; HTTP 401/403 handling and clearing the session are covered by provider fault tests.
- **Complete-track decryption and playback**: the probe decoded a 128 KiB prefix; full-track in-memory decryption is part of the M3 playback-path increment (M3-R1), and sound output is M4.
- **CDN host variability**: the grant host changed between the two runs (`cdnt-stream.dzcdn.net` vs `f-cdnt-stream.dzcdn.net`); the provider must accept the Deezer CDN allowlist and may resolve a different host per request.
- **Public API availability**: `api.deezer.com` answered track and search calls on 2026-12-31 without cookies; the reported January 2027 change remains unconfirmed and the provider must return `Unavailable` without private fallback if it disappears.
- **Audio quality variants**: only the three probed formats (`MP3_128`, `MP3_320`, `FLAC`) were requested and returned; higher FLAC tiers such as FLAC 24-bit were not part of this probe.

## 5. Impact

- The ADR 0015 "to verify" items observable by the probe are closed with PASS; no ADR change is needed. Increment 4 can use the verified gateway methods, public API paths, `URL_MEDIA` base shape, fixed media endpoint, CDN host set and entitlement fields as defaults.
- Increment 5 can rely on the verified striped layout (2 KiB blocks, every third block, fixed IV, per-block reset, MD5-hex track-id folding) and the recorded key fingerprint, while fetching key material at runtime from the verified bundle host and accepting only the expected shape/fingerprint.
- The live record and this note contain no secret; the dated checklist `docs/verification/m3-live-check.md` is the primary evidence, and compliance addendum §11 records the verified minimal private surface.
