//! Default platform wiring for the production composition root (ADR 0002).
//!
//! [`providers`](crate::providers) stays the single construction site for
//! concrete providers; this module opens the default Application Support store
//! and the macOS Keychain credential store and passes them to the registry.

use std::sync::Arc;

use deezly_domain::credential::CredentialStore;
use deezly_domain::error::ProviderError;
use deezly_domain::store::{LibraryIndex, StoreError};
use deezly_keychain::KeychainCredentialStore;
use deezly_provider_deezer::DeezerConfig;
use deezly_store::{OpenedStore, SqliteStore};

use crate::providers::{ProviderRegistry, registered_providers};

/// Error opening the default production wiring.
#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    /// The local store could not be opened.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The Deezer provider could not be constructed.
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

/// Opens the default Application Support store and builds the production
/// provider registry over it, the macOS Keychain credential store and the
/// production Deezer configuration.
///
/// Constructing the wiring does not send any network request and does not
/// access the Keychain; the Keychain is read only when the Deezer provider
/// opens a session.
pub fn default_registry() -> Result<(ProviderRegistry, OpenedStore), RuntimeError> {
    let opened = SqliteStore::open_default()?;
    let index: Arc<dyn LibraryIndex> = Arc::new(opened.store.clone());
    let credentials: Arc<dyn CredentialStore> = Arc::new(KeychainCredentialStore::new());
    let registry = registered_providers(index, credentials, DeezerConfig::default())?;
    Ok((registry, opened))
}
