# ADR 0007 — Authentication and Credential Storage

- Status: Accepted (gate G1, 2026-12-27; maintainer decision G1-D1, 2026-12-27)
- Date: 2026-12-27
- Related: SPEC REQ-205, REQ-601, REQ-604, REQ-208, NFR-005; AGENT.md §9; ADR 0002, ADR 0008, ADR 0009, ADR 0013, ADR 0015
- Evidence: `docs/research/2026-12-27-prototypes.md`, `docs/research/2026-12-27-rust-dependencies.md`, `docs/compliance/deezer.md` §5, `docs/research/2026-12-27-deezer-unofficial-interface.md`

## Context and constraints

- Credentials and tokens, including the Deezer session cookie, are stored only in the macOS Keychain, behind a testable abstraction; never in plaintext preferences, logs or crash reports; sign-out deletes all stored credentials and account-scoped data for that provider (REQ-601).
- No secret is committed; the ARL session cookie is treated as a secret (REQ-208, AGENT.md R5).
- Expired or revoked credentials end the failed operation and request sign-in again; no retry loop (REQ-604).
- Deezer Sign-in (Deezer provider, ADR 0015): the listener uses their own paid Deezer account. The documented OAuth flow requires confidential credentials and no public-client (PKCE) flow is documented or verified (`docs/compliance/deezer.md` §5). Prior art uses the listener's ARL session cookie.
- Any other provider uses only a documented third-party flow and no embedded client secret (REQ-205); OpenSubsonic is deferred (G0 decision D4, not yet decided).
- Verified API (security-framework 3.7.0, MIT OR Apache-2.0, MSRV 1.85): `set_generic_password(&str, &str, &[u8])`, `delete_generic_password(&str, &str)`, `generic_password(PasswordOptions)`, `PasswordOptions::new_generic_password(service, account)` (`security-framework-3.7.0/src/passwords.rs`, `passwords_options.rs`). The G1 spike performed a set/read/delete round-trip with a throw-away service name and deleted its item (`docs/research/2026-12-27-prototypes.md`).
- Not verified: `passwords_options.rs` exposes no accessibility-class setter in 3.7.0; the Keychain item accessibility class (requirement: available after first unlock, this-device-only, not synchronised) must be checked at M3 against the crate or platform extensions. A sandboxed app reads its own Keychain items without an extra entitlement (research note `platform-distribution-ci`).
- The Keychain is not usable in CI (no interactive login session): the real implementation is verified by a dated manual checklist; unit and integration tests use an in-memory fake.

## Questions

1. Which abstraction stores credentials, and what is the real implementation?
2. How does the listener sign in to Deezer in v1, and how is the session validated?
3. What happens on expiry, sign-out and errors?
4. How is the real Keychain verified?

## Options

| Option | Description | Advantages | Costs and risks |
|---|---|---|---|
| **A. `CredentialStore` port + `deezly-keychain` (security-framework generic password) + in-memory fake** | Domain port; real store in own crate using the verified API; ARL entered by the listener in a masked field; fake for tests | Meets REQ-601 literally; smallest dependency; API verified by spike; fake keeps CI hermetic | Real store only testable manually; accessibility class to verify at M3; user must copy the ARL cookie once |
| B. Third-party keyring crate | `keyring` crate behind the same port | Less own code | Version, licence and security posture not verified at G1; adds a dependency for one item type; still needs a manual checklist |
| C. File-based secret store | Secret encrypted in a file with a key stored elsewhere | No Keychain API | Contradicts REQ-601 ("only in the macOS Keychain"); key management risk |
| Minimal option: memory only | Ask the ARL at every launch, keep it in memory only | Nothing on disk | Unusable daily; fails the spirit of REQ-601; no sign-out semantics |

## Decision criteria (defined before scoring)

| Criterion | Weight | Meaning |
|---|---|---|
| C1 Security of secret at rest and in use | 35 % | Keychain-only, minimum exposure, zeroization, no logging |
| C2 Requirement and sandbox fit | 20 % | REQ-601, REQ-605, no extra entitlement |
| C3 Testability through an abstraction | 15 % | Fake store for unit and contract tests |
| C4 Simplicity and maintenance | 15 % | Small code, verified API, few dependencies |
| C5 User experience of sign-in and sign-out | 15 % | One-time sign-in, complete sign-out, clear expiry message |

## Scoring (1–5)

| Criterion (weight) | A | B | C | Minimal |
|---|---|---|---|---|
| C1 (35 %) | 5 | 4 | 2 | 4 |
| C2 (20 %) | 5 | 4 | 1 | 3 |
| C3 (15 %) | 5 | 3 | 2 | 4 |
| C4 (15 %) | 4 | 3 | 3 | 5 |
| C5 (15 %) | 4 | 4 | 4 | 1 |
| **Weighted total** | **4.70** | **3.70** | **2.25** | **3.50** |

## Decision

Adopt **Option A**.

**Port (`deezly-domain`)**

```rust
pub trait CredentialStore: Send + Sync {
    fn store(&self, key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError>;
    fn load(&self, key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError>;
    fn delete(&self, key: &CredentialKey) -> Result<(), CredentialError>;
    fn delete_provider(&self, provider: &ProviderId) -> Result<(), CredentialError>;
}
```

- `CredentialKey { provider, kind }`; kinds in v1: `SessionCookie` (Deezer ARL), and later a documented credential for another provider if one is added.
- `SecretBytes` wraps `Vec<u8>`, zeroizes on drop (`zeroize` 1.9.2) and implements `Debug`/`Display` as `[REDACTED]`. It is not `Serialize`/`Clone` without an explicit method.
- `CredentialError` is a closed enum (`NotFound`, `Denied`, `Unavailable`, `Other`) with the platform cause preserved. `load` returns `Ok(None)` for `NotFound`.

**Real implementation (`deezly-keychain`)**

- Keychain generic password via `security-framework` 3.7.0.
- Service: `app.deezly.music.credentials` (stable working identifier, ADR 0013); account string: `<provider-id>.<kind>` (for example `deezer.session_cookie`).
- Stored data: the secret bytes only (the ARL cookie value for Deezer). No other attributes carry secret material.
- Accessibility class: the item must be readable after first unlock, must not sync to iCloud and must not migrate to another device. `security-framework` 3.7.0 `PasswordOptions` exposes no setter for this (checked 2026-12-27); the setting is verified and applied at M3 (crate platform extensions or a narrow CoreFoundation call under this ADR), with the result recorded in the dated checklist. Until then the item uses the crate default.
- In-memory fake (`MemoryCredentialStore`) in the same crate, `#[cfg(any(test, feature = "testing"))]`, used by all automated tests.
- No secret is written to preferences, SQLite, logs or files anywhere in the workspace.

**Sign-in flow (Deezer, v1)**

1. The listener opens Sign in from the Deezer provider screen; the screen states that Deezly is unofficial and not affiliated with Deezer (REQ-211).
2. The listener pastes their own `arl` cookie value into a masked, non-echoing field (paste or secure text entry; the app never puts it in the clipboard).
3. On submit, the app stores the value through `CredentialStore`, then validates it with one authenticated account request through the provider (exact call verified at M3, ADR 0015). Validation also checks that the account is a paid plan eligible for playback (REQ-210).
4. On success, the account profile is shown; on auth failure the stored item is deleted immediately and a clear error asks the listener to sign in again. No embedded web browser or automated login scraping exists in v1; a web-sign-in flow for Deezer would be a new ADR if ARL paste proves too fragile.

**Session lifecycle**

- The ARL is a long-lived cookie; no refresh token exists. The provider keeps the loaded secret only in memory for the active session.
- `ProviderError::AuthExpired` (HTTP 401/403 or equivalent provider signal, verified at M3) ends the operation; the app deletes the stored item for that provider, clears provider state, cancels pending requests of that provider and shows "Session expired — sign in again". The same credential is never retried automatically (REQ-604).
- Transient errors (`Network`, `RateLimited`, `Unavailable`) never delete the credential and never open the sign-in screen by themselves.
- Sign-out (user action): cancel provider requests → `delete_provider(provider)` in the Keychain → delete account-scoped data for that provider (metadata cache rows ADR 0008, queue snapshot entries of that provider) → clear in-memory provider state, images and account profile. Local library data and settings are untouched (REQ-601, UC-08).

**Verification**

- Automated: port behaviour against the fake (store/load/delete/delete_provider, missing item, error mapping), redaction tests for `SecretBytes`, provider tests that a 401/403 maps to `AuthExpired` without retry and clears the fake store.
- Manual, dated checklist (M3 and M5): sign-in stores an item visible as a generic password with the expected service/account; the secret is not shown in logs (test with `DEEZLY_LOG=debug`) or in the SQLite files; sign-out removes the item (subsequent read fails, as observed in the G1 spike) and account-scoped data; relaunch keeps the session; expired-session simulation asks to sign in again without a retry loop.

## Consequences

- Positive: one documented, testable boundary for secrets; Keychain-only storage as required; CI hermetic through the fake; no new dependency beyond the verified `security-framework`.
- Negative: ARL paste is a manual step; the accessibility class and sandbox behaviour need a manual checklist before M3 is complete.
- Accepted debt: v1 has a single credential kind; multi-account is out of scope.

## Re-examination conditions

- `security-framework` is unmaintained, breaks on a new macOS, or cannot set the required accessibility class.
- Deezer offers a documented public-client sign-in flow, or ARL paste proves unusable in the M3 check.
- The product needs multiple accounts or credentials per provider (changes the key model).
- A second provider needing OAuth PKCE is scheduled: a new ADR extends the port with a token set (access, refresh, expiry) and browser-based redirect handling.

## Sources

- `docs/research/2026-12-27-prototypes.md` (Keychain round-trip result)
- `docs/research/2026-12-27-rust-dependencies.md` (`security-framework` 3.7.0, `zeroize` 1.9.2, `keyring` not verified)
- `docs/compliance/deezer.md` §5 (authentication in an open-source client), §6 rules 1–2
- `security-framework-3.7.0/src/passwords.rs`, `passwords_options.rs` (local cargo registry, read 2026-12-27)
