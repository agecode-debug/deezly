# 2026-12-30 — Keychain Item Accessibility on macOS

- Research date: 2026-12-30
- Question: Can the `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` attribute required by ADR 0007 and the M3 plan be applied to a generic-password item in the macOS login `Keychain` from `security-framework` 3.7.0, or with a narrow CoreFoundation call?
- Used for: ADR 0007 (re-examination condition), M3 increment 2 (`deezly-keychain`), decision M3-R5 (resolved: option 1), `docs/verification/m3-keychain-checklist.md`
- Rule: R2, R3, R6. Isolated prototype under `/tmp` (not committed, deleted at session end); no real credential, no network request.

## Environment

| Item | Value | Source |
|---|---|---|
| Machine | Mac17,3, Apple M5, 24 GB RAM, arm64 | `sysctl -n hw.memsize`, `uname -m` (session, 2026-12-30) |
| macOS | 27.2.1 (build 26B131) | `sw_vers` (session, 2026-12-30) |
| SDK headers | CommandLineTools SDK `MacOSX.sdk` | `xcrun --show-sdk-path` (session, 2026-12-30) |
| Compiler | rustc 1.101.0 (workspace toolchain) | `rust-toolchain.toml` |
| Crate | `security-framework` 3.7.0 (`rust-version` 1.85, MIT OR Apache-2.0) | crates.io metadata, local registry source |

## Sources

1. `security-framework-3.7.0/src/passwords_options.rs`:
   - `set_access_control_options` (line 117) calls `SecAccessControl::create_with_flags(options.bits())`, whose protection defaults to `kSecAttrAccessibleWhenUnlocked`.
   - `set_access_control` (line 124) accepts a `SecAccessControl` built by the caller.
   - `set_access_synchronized` (line 160) adds `kSecAttrSynchronizable` (`Some(false)` targets only the local, non-synchronised item store).
2. `security-framework-3.7.0/src/access_control.rs`:
   - `SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly), flags)` passes `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` to `SecAccessControlCreateWithFlags`.
   - No `PasswordOptions` setter adds `kSecAttrAccessible` directly; `PasswordOptions::query` is public but deprecated.
3. SDK header `Security.framework/Headers/SecItem.h`:
   - `kSecAttrAccessible` (lines 179–193): "currently not supported for macOS keychain items, unless the kSecAttrSynchronizable attribute is also present. If both attributes are specified on either macOS or iOS, the value for the kSecAttrAccessible key may only be one whose name does not end with \"ThisDeviceOnly\", as those cannot sync to another device."
   - `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (lines 593–596): readable after first unlock; never migrates to a new device; available macOS 10.9+.
   - `kSecAttrAccessControl`: access control object, mutually exclusive with `kSecAttrAccess`.
4. SDK header `Security.framework/Headers/SecBase.h`: `errSecUserCanceled = -128` (line 335), `errSecMissingEntitlement = -34018` (line 341), `errSecNotAvailable = -25291` (line 344), `errSecAuthFailed = -25293` (line 346), `errSecItemNotFound = -25300` (line 353), `errSecInteractionNotAllowed = -25308` (line 361).

## Prototype observations (2026-12-30, reference Mac login keychain)

Service `app.deezly.music.credentials.spike`; each item deleted after observation.

| Attempt | Result |
|---|---|
| `set_generic_password_options` + `set_access_synchronized(Some(false))` | Store, load and delete succeed; item visible in `~/Library/Keychains/login.keychain-db` as `class: "genp"` with the expected service and account; no entitlement needed. |
| `set_access_synchronized(Some(true))` | Store fails with `-34018` (`errSecMissingEntitlement`); no item created. |
| `PasswordOptions::set_access_control(SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly), 0))`, with or without `set_access_synchronized(Some(false))` | SecItemAdd fails with `-34018` (`errSecMissingEntitlement`); no item created. The same failure occurs with `create_with_protection(None, 0)` and with `set_access_control_options`. |
| Direct `SecItemAdd` with `kSecAttrSynchronizable = false` and `kSecAttrAccessible = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` | Returns `errSecSuccess`, but the stored item has no accessibility attribute: `SecItemCopyMatching` attributes and `/usr/bin/security find-generic-password` show no `pdmn`/accessibility entry, identical to an item added without the attribute. The SDK header documents why (see source 3). |
| Direct `SecItemAdd` with `kSecUseDataProtectionKeychain = true` (with or without the attribute) | Fails with `-34018` (`errSecMissingEntitlement`): the data protection keychain needs a signing/provisioning entitlement. |

## Finding

- The crate API for accessibility (`set_access_control` / `set_access_control_options`) cannot create a generic-password item in the file-based login `Keychain` from an unsigned binary: `SecItemAdd` returns `errSecMissingEntitlement` (-34018).
- The narrow CoreFoundation route allowed by ADR 0007 (`kSecAttrAccessible` in the `SecItemAdd` dictionary) is accepted by the API but not persisted for file-based `Keychain` items on macOS; the SDK header documents that the attribute is unsupported there unless `kSecAttrSynchronizable` is present, and `ThisDeviceOnly` values cannot synchronise. Setting the attribute would therefore be a false claim (R6).
- The data protection keychain would enforce the attribute but requires app signing and the `keychain-access-groups` entitlement, which belongs to packaging (ADR 0013, M5); it is not available to the current unsigned development binary or CI.
- `set_access_synchronized(Some(false))` works through the crate API and restricts store, load and delete to the local, non-synchronised `Keychain` store. The item then lives only in the login keychain (no iCloud Keychain sync) with the crate default file-based protection.

## Impact and recommendation

- M3 increment 2 implements `KeychainCredentialStore` with `set_access_synchronized(Some(false))` and the crate default accessibility; no `unsafe` was added because a narrow CoreFoundation call does not achieve the attribute.
- ADR 0007's re-examination condition ("cannot set the required accessibility class") is met. Under R3/R7 the gap is recorded, not silently accepted: decision **M3-R5** is submitted to the maintainer with two options:
  1. **Recommended**: accept the documented behaviour for M3 (local, non-synchronised login-keychain item with crate default protection; no iCloud sync; readable while the login keychain is unlocked) and re-examine at packaging (ADR 0013) when a signed app with the data protection keychain entitlement can enforce `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
  2. Block production use of the Keychain store until a signed build with the data protection keychain entitlement can be verified; keep the store behind the `testing` fake in the meantime.
- **Resolution (2026-12-30)**: maintainer answer « Je valide continue » accepted option 1 — the documented local, non-synchronised login-keychain behaviour is accepted for M3 and will be re-examined at packaging (ADR 0013) with a signed data protection keychain entitlement; option 2 was not chosen.
- The dated checklist `docs/verification/m3-keychain-checklist.md` records the manual verification of the implemented behaviour.
