//! macOS `Keychain` credential store and in-memory test double (ADR 0007).
//!
//! [`KeychainCredentialStore`] implements the domain [`CredentialStore`] port
//! with generic-password items in service [`KEYCHAIN_SERVICE`] and account
//! `<provider>.<kind>` (through [`CredentialKey::account`]). Items are read
//! and written in the local, non-synchronised keychain store with
//! `security-framework` 3.7.0. [`MemoryCredentialStore`] (feature `testing`,
//! or unit tests) keeps credentials in memory for automated tests.
//!
//! # Accessibility attribute
//!
//! `security-framework` 3.7.0 cannot apply the
//! `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` attribute on the macOS
//! file-based keychain: `set_access_control` fails with
//! `errSecMissingEntitlement` (-34018) on an unsigned binary, the data
//! protection keychain also requires an entitlement, and the system header
//! (`SecItem.h`) states that `kSecAttrAccessible` is not supported on macOS
//! keychain items unless `kSecAttrSynchronizable` is present, while
//! `ThisDeviceOnly` values cannot synchronise. Items therefore use the crate
//! default plus `set_access_synchronized(Some(false))`. The verification and
//! the open decision are recorded in `docs/verification/m3-keychain-checklist.md`
//! and `docs/research/2026-12-30-keychain-accessibility.md`.

use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::ids::ProviderId;
use security_framework::base::Error as PlatformError;
use security_framework::passwords::{
    PasswordOptions, delete_generic_password_options, generic_password,
    set_generic_password_options,
};

#[cfg(any(test, feature = "testing"))]
mod memory;
#[cfg(any(test, feature = "testing"))]
pub use memory::MemoryCredentialStore;

#[cfg(test)]
mod tests;

/// Service name of every credential item in the macOS `Keychain` (ADR 0007).
pub const KEYCHAIN_SERVICE: &str = "app.deezly.music.credentials";

// Status codes from the macOS SDK `SecBase.h` (Security.framework); the
// `security-framework` crate exposes only some of them as constants.
const ERR_SEC_USER_CANCELED: i32 = -128;
const ERR_SEC_NOT_AVAILABLE: i32 = -25291;
const ERR_SEC_AUTH_FAILED: i32 = -25293;
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = -25308;
const ERR_SEC_MISSING_ENTITLEMENT: i32 = -34018;

/// macOS `Keychain` implementation of [`CredentialStore`] (ADR 0007).
#[derive(Debug, Default, Clone, Copy)]
pub struct KeychainCredentialStore;

impl KeychainCredentialStore {
    /// Creates a store backed by the user's default `Keychain`.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl CredentialStore for KeychainCredentialStore {
    fn store(&self, key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError> {
        set_generic_password_options(secret.expose(), options(key)).map_err(map_platform_error)
    }

    fn load(&self, key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError> {
        loaded_secret(generic_password(options(key)))
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), CredentialError> {
        deleted_result(delete_generic_password_options(options(key)))
    }

    fn delete_provider(&self, provider: &ProviderId) -> Result<(), CredentialError> {
        let keys = CredentialKind::ALL.map(|kind| CredentialKey::new(provider.clone(), kind));
        delete_all(keys, |key| self.delete(key))
    }
}

fn loaded_secret(
    result: Result<Vec<u8>, PlatformError>,
) -> Result<Option<SecretBytes>, CredentialError> {
    match result {
        Ok(bytes) => Ok(Some(SecretBytes::new(bytes))),
        Err(error) if error.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
        Err(error) => Err(map_platform_error(error)),
    }
}

fn deleted_result(result: Result<(), PlatformError>) -> Result<(), CredentialError> {
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
        Err(error) => Err(map_platform_error(error)),
    }
}

// Every key is attempted (best-effort sign-out); the first error is returned.
fn delete_all(
    keys: impl IntoIterator<Item = CredentialKey>,
    mut delete: impl FnMut(&CredentialKey) -> Result<(), CredentialError>,
) -> Result<(), CredentialError> {
    let mut first_error = None;
    for key in keys {
        if let Err(error) = delete(&key)
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn options(key: &CredentialKey) -> PasswordOptions {
    let mut options = PasswordOptions::new_generic_password(KEYCHAIN_SERVICE, &key.account());
    // Target only the local, non-synchronised keychain item store.
    options.set_access_synchronized(Some(false));
    options
}

fn map_platform_error(error: PlatformError) -> CredentialError {
    match error.code() {
        ERR_SEC_AUTH_FAILED | ERR_SEC_USER_CANCELED | ERR_SEC_MISSING_ENTITLEMENT => {
            CredentialError::denied(error)
        }
        ERR_SEC_NOT_AVAILABLE | ERR_SEC_INTERACTION_NOT_ALLOWED => {
            CredentialError::unavailable(error)
        }
        _ => CredentialError::other(error),
    }
}
