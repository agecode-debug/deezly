# Isolated spikes

Experimental prototypes allowed by AGENT.md §3.2 and §5.3 during gate G1 (architecture)
to settle open technical questions. They are **not product code** (R9), are excluded from the
future product workspace and CI, and their conclusions are recorded in `docs/research/`.

| Spike | Question | Conclusion |
|---|---|---|
| `ui-smoke/` | Does the proposed Rust UI stack (eframe 0.38.1 with the wgpu backend and AccessKit enabled) compile and link on the maintainer's toolchain, and what is the size of a release binary? | `docs/research/2026-12-27-prototypes.md` |
| `stack-smoke/` | Do the proposed core crates (Symphonia, cpal, Blowfish/CBC/MD5, security-framework, rusqlite, reqwest + tokio, rtrb) compile and pass minimal checks on this machine? | `docs/research/2026-12-27-prototypes.md` |

Rules for spikes: no network calls to real providers, no real credentials, no real decryption keys;
any Keychain probe uses a unique throw-away service name and deletes its item.
