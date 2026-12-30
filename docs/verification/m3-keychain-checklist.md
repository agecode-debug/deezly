# M3 Keychain Checklist — Real macOS Keychain Verification

- Date: 2026-12-30
- Milestone: M3 (first real providers), increment 2 — Keychain credential store
- Requirements: REQ-205, REQ-601, NFR-005; ADR 0007; decision M3-R5 (option 1)
- Machine: Mac17,3 (Apple M5), 24 GB RAM, macOS 27.2.1 (26B131), arm64 — reference machine
- Rule: R6, AGENT.md §10.2. The real `Keychain` cannot run in CI (no interactive login session): automated tests use `MemoryCredentialStore`; this checklist verifies `KeychainCredentialStore` manually on the reference Mac. No real credential is used; the two synthetic values are test fixtures.

## Harness

- Command: `cargo test -p deezly-keychain --test manual_keychain -- --ignored --exact manual_keychain_round_trip --nocapture`
- Test file: `crates/deezly-keychain/tests/manual_keychain.rs` (ignored in CI; uses service `app.deezly.music.credentials` and account `deezly-checklist.session_cookie`; deletes the item at the end; the parent test spawns a child process to load the stored item).
- Clean start check: `security find-generic-password -s app.deezly.music.credentials -a deezly-checklist.session_cookie` exits 44 (item not found) before the run.
- Environment: `DEEZLY_LOG=debug` set for the run.

## Results

| # | Check | Method | Result |
|---|---|---|---|
| 1 | Store a credential | `store(key, synthetic secret 1)` through `KeychainCredentialStore` | Pass |
| 2 | Read the credential | `load(key)` returns the synthetic secret 1 bytes | Pass |
| 3 | Visible generic-password item with expected service and account | `/usr/bin/security find-generic-password -s app.deezly.music.credentials -a deezly-checklist.session_cookie` (no `-g`, no `-w`, secret not printed) | Pass: keychain `~/Library/Keychains/login.keychain-db`, `version: 512`, `class: "genp"`, service `app.deezly.music.credentials`, account `deezly-checklist.session_cookie`; secret not present in the listing |
| 4 | Persistence across relaunch | Parent test spawns a new process of the test binary (`--ignored --exact manual_keychain_child_load`), which loads the item through a fresh `KeychainCredentialStore` and compares it with synthetic secret 1 | Pass |
| 5 | Replace (overwrite) a credential | `store(key, synthetic secret 2)`, then `load(key)` returns synthetic secret 2 | Pass |
| 6 | Delete a credential | `delete(key)` succeeds; `load(key)` returns `Ok(None)`; `security find-generic-password` exits 44 | Pass |
| 7 | Delete a provider (sign-out primitive) | Store again, `delete_provider(provider)` succeeds; `load(key)` returns `Ok(None)`; `delete` on the missing item is `Ok(())` | Pass |
| 8 | No secret in logs or store files | Run with `DEEZLY_LOG=debug`; log contains 0 occurrences of the synthetic secret; `deezly-keychain` has no filesystem write path; no Application Support directory or SQLite file is created by this test | Pass |
| 9 | Absence after sign-out | Same as check 7: the Keychain item is absent after `delete_provider`; full sign-out cleanup of account-scoped data arrives with increments 5–6 and M4 (ADR 0007) | Pass for the Keychain item |
| 10 | Accessibility attribute `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` | Verified against `security-framework` 3.7.0 and SDK headers; see `docs/research/2026-12-30-keychain-accessibility.md` | **Not achievable on the file-based login Keychain without a signing entitlement** (crate `set_access_control` and data protection keychain fail with `errSecMissingEntitlement` -34018; direct `kSecAttrAccessible` is accepted but not stored, as documented in `SecItem.h`). The implemented store uses `set_access_synchronized(Some(false))` (local, non-synchronised item) and the crate default accessibility. Decision M3-R5: option 1 accepted (maintainer answer « Je valide continue »): local, non-synchronised login-keychain item accepted for M3; re-examine at packaging (ADR 0013). |

## Run output (trimmed)

```
running 1 test
visible item: class genp, service app.deezly.music.credentials, account deezly-checklist.session_cookie
relaunch persistence: a new process loaded the item
delete and delete_provider: item absent
test manual_keychain_round_trip ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.09s
```

- After the run: `security find-generic-password` exits 44; no leftover item in the login `Keychain`.
- Automated suite for the same increment: `deezly-keychain tests::{memory_store_round_trips_overwrites_and_deletes_secrets, memory_delete_provider_removes_only_that_provider, memory_store_debug_redacts_stored_secrets, keychain_errors_map_to_closed_kinds_with_platform_cause, load_converts_missing_item_to_none_and_keeps_other_errors, delete_accepts_missing_item_and_keeps_other_errors, delete_all_attempts_every_key_and_returns_first_error}` (119 passed, 2 ignored manual tests skipped in CI).

## Decision M3-R5 (resolved)

The accessibility-class gap was submitted to the maintainer (R3, R7) with the options and recommendation in `docs/research/2026-12-30-keychain-accessibility.md`. Maintainer answer « Je valide continue » (2026-12-30) accepted option 1: the documented local, non-synchronised login-keychain behaviour is accepted for M3, with re-examination at packaging (ADR 0013) when a signed build with the data protection keychain entitlement can enforce `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. Option 2 (block production use of the real Keychain store until then) was not chosen.
