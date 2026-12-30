//! In-memory credential store for automated tests (ADR 0007).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use deezly_domain::credential::{CredentialError, CredentialKey, CredentialStore, SecretBytes};
use deezly_domain::ids::ProviderId;

/// In-memory implementation of [`CredentialStore`] for automated tests.
///
/// Secrets live only in process memory; replacing or removing an entry drops
/// the previous [`SecretBytes`], which zeroizes it.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<HashMap<CredentialKey, SecretBytes>>,
}

impl MemoryCredentialStore {
    /// Creates an empty in-memory store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn store(&self, key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError> {
        {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            entries.insert(key.clone(), SecretBytes::new(secret.expose().to_vec()));
        }
        Ok(())
    }

    fn load(&self, key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError> {
        let loaded = {
            let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            entries
                .get(key)
                .map(|secret| SecretBytes::new(secret.expose().to_vec()))
        };
        Ok(loaded)
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), CredentialError> {
        {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            drop(entries.remove(key));
        }
        Ok(())
    }

    fn delete_provider(&self, provider: &ProviderId) -> Result<(), CredentialError> {
        {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            entries.retain(|key, _| &key.provider != provider);
        }
        Ok(())
    }
}
