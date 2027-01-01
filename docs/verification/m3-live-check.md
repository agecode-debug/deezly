# M3 Live Check — Deezer Paid-Account Probe

- Date: 2026-12-31 (updated 2027-01-01 with the M3-R6 complete-track run, §7)
- Milestone: M3 — First real providers (Deezer primary), increment 3 — isolated live verification gate; M3-R6 complete-track check added 2027-01-01
- Requirements: REQ-206, REQ-207, REQ-208, REQ-209, REQ-210, NFR-005; ADR 0015; decisions M3-R1, M3-R2
- Machine: Mac17,3 (Apple M5, 24 GB RAM), macOS 27.2.1 (26B131), arm64 — reference Mac
- Probe (2026-12-31 runs): `spikes/deezer-probe/` release binary built from `main` at `ff24144` (PR #26); offline suite 36 tests. The 2027-01-01 M3-R6 run used the increment 6 release binary and 39 offline tests (§7).
- Account: the maintainer's own paid Deezer account; known public track `3135556`
- Rule: R2, R3, R5, R6, AGENT.md §10.2 and §10.3. The maintainer ran the probe in their own terminal and pasted the redacted transcripts into the session; the agent sent no live request. This record contains no ARL, token, signed URL, user id, e-mail, title, audio byte or key byte.

## 1. Summary

1. Two runs were executed on 2026-12-31 under the M3-R2 protocol: a read-only run (`allow_writes=false`) and a run with the approved bounded account writes (`allow_writes=true`).
2. Both runs ended `RESULT | PASS` with `failures=0` and `findings=0`: the read-only run printed 4 gaps (the three write gaps plus `rate_limit.responses`), the `--allow-writes` run printed 2 gaps (`rate_limit.responses` and `listen.threshold`).
3. The ARL (192 hexadecimal characters) was stored through the probe's `--store-credential` mode into `KeychainCredentialStore` (service `app.deezly.music.credentials`, account `deezer.session_cookie`), read only through the Keychain store, and deleted at exit; `keychain.delete` passed with `item_absent_after_exit=true` in both runs.
4. All probe-exercised ADR 0015 "to verify" items pass, except the two recorded gaps in §4: session and expiry surface, paid plan and entitlement fields, `deezer.pageProfile` playlists and artists, loved-tracks `playlist.getSongs`, `song.getData`, public API track and search, media endpoint and formats, CDN ranged reads, seek alignment, runtime key extraction, striped decryption and in-memory FLAC decode, bounded playlist/favourite writes with restoration, and one `log.listen` report.
5. Account writes left no leftover state: the temporary private playlist was deleted and absent from the account playlist list, favourites were restored to the prior state, the Keychain item was absent after exit, and no secret appeared in the transcript. Explicit gaps: rate-limit responses were not provoked and the server listen threshold is not observable from one transition report.

## 2. Probe hardening during the live gate

The live runs exposed probe-side assumptions that were corrected on `main` before the final passing runs. Each change was delivered by pull request, rebased, and checked by CI and local offline probe checks.

| PR | Merge commit | Change | PR CI (`ci`) | `main` CI |
|---|---|---|---|---|
| [#22](https://github.com/agecode-debug/deezly/pull/22) | `dfe2364` | Replay gateway session cookies (`sid`) with the ARL, bootstrap `deezer.getUserData` with `api_token=null`, one retry of the authenticated read, safe credential/session diagnostics | [52888389370](https://github.com/agecode-debug/deezly/actions/runs/52888389370) success | [52888646759](https://github.com/agecode-debug/deezly/actions/runs/52888646759) success |
| [#23](https://github.com/agecode-debug/deezly/pull/23) | `729d332` | Add `--store-credential`: read up to 4097 bytes from stdin, require 192 hex characters, store through `KeychainCredentialStore`, print only length/booleans. `/usr/bin/security add-generic-password ... -w` truncates at 128 bytes (verified with a synthetic value in PR #23) | [52890221936](https://github.com/agecode-debug/deezly/actions/runs/52890221936) success | [52890394180](https://github.com/agecode-debug/deezly/actions/runs/52890394180) cancelled |
| [#24](https://github.com/agecode-debug/deezly/pull/24) | `6cbcfd7` | Accept `URL_MEDIA` as the HTTPS `media.deezer.com` base URL or `/v1/get_url`; the probe still calls the fixed `MEDIA_URL`; reject other hosts/ports/userinfo/paths with a sanitized `FINDING`; keep dots in displayed host names | [52891410215](https://github.com/agecode-debug/deezly/actions/runs/52891410215) success | [52892264997](https://github.com/agecode-debug/deezly/actions/runs/52892264997) success |
| [#25](https://github.com/agecode-debug/deezly/pull/25) | `bcc5152` | Accept HTTPS `deezer.com` and `dzcdn.net` hosts/subdomains, default port, without userinfo, for signed CDN sources and public assets; keep media endpoint and catalogue allowlists narrow; print sanitized host and rejection reason in the media `FINDING` | [52893015572](https://github.com/agecode-debug/deezly/actions/runs/52893015572) success | [52893275390](https://github.com/agecode-debug/deezly/actions/runs/52893275390) success |
| [#26](https://github.com/agecode-debug/deezly/pull/26) | `ff24144` | Add explicit `EofPolicy` to the in-memory Symphonia decode; accept unexpected EOF only for the bounded prefix after decoded audio samples (`prefix_truncated_eof=true`); strict mode and zero decoded samples still fail; synthetic truncated-FLAC test | [52893933274](https://github.com/agecode-debug/deezly/actions/runs/52893933274) success | [52894154710](https://github.com/agecode-debug/deezly/actions/runs/52894154710) success |

The final offline probe checks on `ff24144`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --offline` (36 passed), `cargo build --release --offline`, `gitleaks dir --redact` (no leaks).

## 3. ADR 0015 verification items — results

Read-only and `--allow-writes` runs produced the same results unless noted. `RESULT | PASS` lines: read-only `failures=0 findings=0 gaps=4`; `--allow-writes` `failures=0 findings=0 gaps=2`.

| ADR 0015 item | Transcript item(s) | Result | Redacted observation |
|---|---|---|---|
| Credential and environment | `credential.shape`, `probe`, `keychain.load` | PASS | `arl_length=192`, `expected_length_ok=true`, `arl_hex=true`; `loaded=true` from `KeychainCredentialStore`; `track_id=3135556`, read-only `allow_writes=false` then `allow_writes=true`, `rate_limit=1_per_s burst=5` |
| Gateway session and user data | `session.user_data`, `plan.paid` | PASS | `authenticated=true`, `user_id_positive=true`, `user_token_present=false`, `check_form_present=true`, `loved_tracks_present=true`, `url_media_present=true`; `offer_class=paid`, `offer_name_present=true` |
| Session-expiry signal | `session.expiry_signal` | PASS | Anonymous call without cookie: `anonymous_error_present=false`, `anonymous_error_code=none`, `anonymous_error_kind=none`, `anonymous_user_id_zero=true` |
| Media endpoint discovery | `endpoint.media_url` | PASS | `host=media.deezer.com`, `scheme_https=true`, `url_media_path_kind=base`, `media_call_endpoint=media.deezer.com/v1/get_url` |
| Entitlement fields and playback | `entitlement.fields`, `entitlement.values`, `entitlement.playback` | PASS | All nine fields present (`web_streaming`, `web_hq`, `web_lossless`, `license_token`, `expiration_timestamp`, `license_country`, `audio_quality_default_preset`, `too_many_devices`, `ads_audio`); `web_streaming=true`, `web_hq=true`, `web_lossless=true`, `ads_audio=false`, `too_many_devices=false`, `license_expiry_future=true` |
| Public catalogue | `public.track`, `public.search` | PASS | `api.deezer.com` without cookie: `public.track` status `200`, `id_matches=true`, `title_present=true`; `public.search` status `200`, `data_array=true`, `count=1` |
| Account library reads | `library.playlists`, `library.artists`, `library.favourites`, `library.song_data` | PASS | `deezer.pageProfile` playlists: `data_array=true`, `count=2`; artists: `data_array=true`, `count=11`; loved tracks: `data_array=true`, `count=119`, `ids_parsed=true`; `song.getData`: `track_token_present=true`, `fallback_present=false`, `gain_present=true` |
| Key location, matcher, fingerprint | `key.extraction` | PASS | `bundle_host=cdn-files.dzcdn.net`, `bundle_bytes=4004900`, `candidate_index=1`, `candidates=1`, `skipped_outside_hosts=0`, `first_half_matches=1`, `second_half_matches=1`; public fingerprint `344c298a78853048c64a104b5265badf0fbe6fdab047670bb5889bf742cbdaf0` |
| Media request and response shape | `media.get_url.MP3_128`, `media.get_url.MP3_320`, `media.get_url.FLAC` | PASS (all three) | Each: `media_type=FULL`, `cipher=BF_CBC_STRIPE`, requested/returned format match, `sources=2`, `nbf_present=true`, `nbf_allows_now=true`, `exp_present=true`, `expires_future=true`; source host `cdnt-stream.dzcdn.net` in the read-only run and `f-cdnt-stream.dzcdn.net` in the `--allow-writes` run |
| CDN ranged GET and headers | `cdn.range`, `cdn.seek_range` | PASS | Host `cdnt-stream.dzcdn.net` (read-only) or `f-cdnt-stream.dzcdn.net` (`--allow-writes`); `cdn.range`: status `206`, `content_range_present=true`, `range_matches=true`, `total_bytes=25275843`, `received_bytes=131072`, `cookie_sent=false`; `cdn.seek_range`: status `206`, requested `6144-12287`, `content_range_present=true`, `range_matches=true`, `received_bytes=6144`, `cookie_sent=false` |
| Decryption layout on a real track | `decrypt.layout` | PASS | `block_size=2048`, `stripe=3`, `iv=0001020304050607`, `md5_role=track_id`, `reset_per_block=true`, `format_hint=flac`, `prefix_truncated_eof=true`, `codec=AudioCodecId8192`, `packets=28`, `samples=229376`, `sample_rate=44100`, `channels=2`, `duration_s=2.60` (128 KiB prefix) |
| Seek alignment | `decrypt.seek_align` | PASS | `requested_offset=6144`, `aligned_start=6144`, `block_index=3`, `drop_prefix=0`, `slice_len=6144`, `equal=true` |
| Account playlist writes (`--allow-writes`) | `writes.playlist` | PASS | `create=ok`, `update=ok`, `add_songs=ok`, `read_songs=1`, `read_contains_track=true`, `remove_songs=ok`, `delete=ok`, `absent_after_delete=true` |
| Account favourite writes (`--allow-writes`) | `writes.favourites` | PASS | `prior_favourite=false`, `first_op=add=ok`, `after_first_contains_match=true`, `second_op=remove=ok`, `state_restored=true` |
| Listen report (`--allow-writes`) | `listen.report` | PASS | `transition=skip`, `format=FLAC`, `timestamp_offset_s=1`, `error_present=false` |
| Keychain deletion | `keychain.delete` | PASS (both runs) | `delete=ok`, `item_absent_after_exit=true`, service `app.deezly.music.credentials`, account `deezer.session_cookie` |

## 4. Gaps (recorded, not waived)

| Gap | Runs | Detail |
|---|---|---|
| `rate_limit.responses` | Both | HTTP 429/503 responses were not provoked; the guardrail forbids deliberately triggering them (ADR 0015 rate-limit policy). |
| `writes.playlist`, `writes.favourites`, `listen.report` | Read-only only | Skipped without `--allow-writes` (M3-R2); all passed in the `--allow-writes` run. |
| `listen.threshold` | `--allow-writes` | The server qualification threshold is not observable from one transition report; one `log.listen` transition with `format=FLAC`, `timestamp_offset_s=1` returned no error. The listener-side rule and its re-verification with the M4 audio buffers remain at M3 increment 5 / M4. |

## 5. Deviations and observations

- `URL_MEDIA` returned by `deezer.getUserData` is the HTTPS base `https://media.deezer.com` (`url_media_path_kind=base`), not the full endpoint. The probe validates the shape and still calls the fixed `https://media.deezer.com/v1/get_url`.
- Signed media source hosts are on `dzcdn.net`: `cdnt-stream.dzcdn.net` was observed in the read-only run and `f-cdnt-stream.dzcdn.net` in the `--allow-writes` run. Both are HTTPS `dzcdn.net` subdomains; the probe rejects any other host, non-default port or userinfo.
- `/usr/bin/security add-generic-password ... -w` truncates its input at 128 bytes (verified with a synthetic value in PR #23); the 192-character ARL is therefore stored through the probe's `--store-credential` mode using `KeychainCredentialStore`.
- The 2026-12-31 probe decoded a 128 KiB prefix of the decrypted FLAC stream (bounded range and memory), not the complete 25 MB track; complete-track in-memory decryption was then added to the isolated probe (`--full-track`) and passed live on 2027-01-01 (§7; sound output at M4).
- The anonymous expiry surface returned no explicit error code: the observed expiry signal is the zero anonymous user id with no error envelope. Explicit HTTP 401/403 handling remains covered by provider tests at M3 increment 4.
- Free-plan refusal, explicit auth-error codes, rate-limit responses and the listen qualification threshold were not exercised live; they remain provider unit/fault-test or later-verification items.
- No secret appeared in either transcript; the probe deleted the Keychain item before exit (`item_absent_after_exit=true`).

## 6. Records produced

- `docs/research/2026-12-30-deezer-live-verification.md` — verified protocol facts and observations from the live service.
- `docs/compliance/deezer.md` §11 — dated addendum listing the verified minimal private surface and confirming the classifications.
- This record closes the live verification gate of M3 increment 3; increment 4 (Deezer provider session, catalogue, search, account library, rate limiter) followed.
- `docs/verification/m3-live-check.md` §7 — dated M3-R6 complete-track run of 2027-01-01 (`--full-track`), which passed and closes exit criterion 6 at provider level under M3-R1.

## 7. M3-R1 complete-track live check (2027-01-01) — M3-R6 passed

- Date: 2027-01-01; machine: reference Mac (Mac17,3 Apple M5, 24 GB RAM, macOS 27.2.1 (26B131), arm64); account: the maintainer's own paid Deezer account; track id `3135556`; probe: read-only `--full-track` release binary built from the increment 6 code (commit `076416e`, merged on `main` at `9f4bc38`; later commits are docs-only); offline probe suite 39 tests.
- Rule: M3-R2; the maintainer ran the probe in their own terminal and pasted the redacted transcript; the agent sent no live request and handled no secret. This record contains no ARL, token, signed URL, user id, e-mail, title, audio byte or key byte.
- Command: `deezer-probe --full-track` (read-only; no `--allow-writes`). The ARL (192 hexadecimal characters) was stored through `--store-credential` into `KeychainCredentialStore` (service `app.deezly.music.credentials`, account `deezer.session_cookie`), read only through the Keychain store, and deleted at exit: `INFO | keychain.delete | delete=ok` and `CHECK | keychain.delete | PASS | item_absent_after_exit=true`.
- Result: `RESULT | PASS | failures=0 findings=0 gaps=4`. Gaps: `rate_limit.responses` (not provoked: guardrail forbids deliberately triggering HTTP 429/503) and the three skipped write checks without `--allow-writes` (`writes.playlist`, `writes.favourites`, `listen.report`); no `FINDING`.
- Read-only checks repeated and passed as on 2026-12-31: public API track and search (HTTP 200); session expiry surface (anonymous user id zero), authenticated user data, paid plan, entitlement fields and playback (web_streaming, web_hq, web_lossless true; ads_audio, too_many_devices false; license expiry in future), media endpoint base `media.deezer.com`; library reads (playlists 2, artists 11, favourites 119), `song.getData` with track token, no fallback, gain present; key extraction from `cdn-files.dzcdn.net` bundle (4,004,900 bytes, candidate 1/1, public SHA-256 fingerprint `344c298a78853048c64a104b5265badf0fbe6fdab047670bb5889bf742cbdaf0`); media grants MP3_128, MP3_320 and FLAC (`FULL`, `BF_CBC_STRIPE`, two sources, validity fields); CDN 206 ranged GET on `cdnt-stream.dzcdn.net` with total `25275843` bytes and 128 KiB prefix; seek range `6144-12287`; seek alignment equal; prefix decryption and in-memory decode (28 packets, 229,376 samples, 44.1 kHz stereo, 2.60 s, `prefix_truncated_eof=true`).
- Complete-track evidence (M3-R6): `CHECK | playback.full_track | PASS | format=FLAC total_bytes=25275843 ranges=96 cipher=BF_CBC_STRIPE decrypt=ok full_decode=ok strict_eof=true codec=AudioCodecId8192 packets=2438 samples=19969656 sample_rate=44100 channels=2 duration_s=226.41`. The probe reused the verified 128 KiB prefix, fetched the remaining stream in 96 sequential 256 KiB CDN ranges (bounded to 64 MiB), verified every `Content-Range` and the constant total, decrypted the complete stream in memory and strictly decoded every frame with `EofPolicy::RejectTruncated` (no truncated-EOF acceptance). `keychain.delete` passed and no audio, ciphertext, plaintext, key or signed URL was written to disk or printed.
- Open gaps unchanged (M3-D7): `playlist.update` with `title` remains live-unverified (the 2026-12-31 `--allow-writes` run used `description`); `listen.threshold` is not observable from one transition report; `rate_limit.responses` was not provoked. `listen.report` itself passed in the 2026-12-31 `--allow-writes` run.
- Outcome: decision M3-R6 is satisfied; exit criterion 6 is demonstrated at M3 scope under M3-R1 (complete track decrypted in memory and strictly decoded as valid audio; visible onboarding/About screens and sound output arrive at M4). M3 moves to **Ready to close — to ratify** pending maintainer decisions M3-R7 (ratify and close M3) and M3-R8 (write the M4 plan).
