# Isolated spikes

Experimental prototypes allowed by AGENT.md §3.2 and §5.3 during gate G1 (architecture)
to settle open technical questions. They are **not product code** (R9), are excluded from the
future product workspace and CI, and their conclusions are recorded in `docs/research/`.

| Spike | Question | Conclusion |
|---|---|---|
| `ui-smoke/` | Does the proposed Rust UI stack (eframe 0.38.1 with the wgpu backend and AccessKit enabled) compile and link on the maintainer's toolchain, and what is the size of a release binary? | `docs/research/2026-12-27-prototypes.md` |
| `stack-smoke/` | Do the proposed core crates (Symphonia, cpal, Blowfish/CBC/MD5, security-framework, rusqlite, reqwest + tokio, rtrb) compile and pass minimal checks on this machine? | `docs/research/2026-12-27-prototypes.md` |
| `deezer-probe/` | Does the prior-art Deezer surface (gateway calls, media grant, CDN ranges, runtime key extraction, striped decryption, listen report) match the live service under the ADR 0015 guardrails and decision M3-R2? | Live verification gate, M3 increment 3 — passed 2026-12-31 (read-only and `--allow-writes`); evidence in `docs/verification/m3-live-check.md` and `docs/research/2026-12-30-deezer-live-verification.md`; runbook in `spikes/deezer-probe/README.md` |

Rules for spikes: no network calls to real providers, no real credentials, no real decryption keys;
any Keychain probe uses a unique throw-away service name and deletes its item. The only
exception is `deezer-probe/`, the dated M3 live-verification gate explicitly approved by
decision M3-R2: it contacts Deezer only when run by the maintainer in their own terminal
with their paid account, reads the ARL only through `KeychainCredentialStore` (service
`app.deezly.music.credentials`, account `deezer.session_cookie`), deletes the Keychain item at
exit, never prints secrets, keys, signed URLs or user data, limits account writes to the
approved bounds, and never runs in CI.
