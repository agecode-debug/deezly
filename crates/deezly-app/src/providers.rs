//! Provider registry: the single construction site for concrete providers
//! (ADR 0002 rule 4, REQ-102).

use std::fmt;
use std::sync::Arc;

use deezly_domain::credential::CredentialStore;
use deezly_domain::error::ProviderError;
use deezly_domain::provider::MusicProvider;
use deezly_domain::store::LibraryIndex;
use deezly_provider_deezer::{DeezerConfig, DeezerProvider};
use deezly_provider_fake::FakeProvider;
use deezly_provider_local::LocalProvider;

/// Registry entry pairing a provider's declared identifier with its port.
#[derive(Clone)]
pub struct ProviderEntry {
    /// Identifier returned by `MusicProvider::id`.
    pub id: String,
    /// Shared provider port.
    pub provider: Arc<dyn MusicProvider>,
}

impl fmt::Debug for ProviderEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderEntry")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl ProviderEntry {
    /// Builds an entry from a provider port, reading its declared identifier.
    #[must_use]
    pub fn new(provider: Arc<dyn MusicProvider>) -> Self {
        Self {
            id: provider.id().to_owned(),
            provider,
        }
    }
}

/// Registered providers in display order, with concrete handles for app
/// services that need provider-specific operations.
pub struct ProviderRegistry {
    entries: Vec<ProviderEntry>,
    local: Arc<LocalProvider>,
    deezer: Arc<DeezerProvider>,
}

impl fmt::Debug for ProviderRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<&str> = self.entries.iter().map(|entry| entry.id.as_str()).collect();
        formatter
            .debug_struct("ProviderRegistry")
            .field("ids", &ids)
            .finish_non_exhaustive()
    }
}

impl ProviderRegistry {
    /// Returns every registered provider in display order.
    #[must_use]
    pub fn entries(&self) -> &[ProviderEntry] {
        &self.entries
    }

    /// Returns the provider entry with the given identifier, if registered.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&ProviderEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Returns the file-backed local provider handle.
    #[must_use]
    pub const fn local(&self) -> &Arc<LocalProvider> {
        &self.local
    }

    /// Returns the unofficial Deezer provider handle.
    #[must_use]
    pub const fn deezer(&self) -> &Arc<DeezerProvider> {
        &self.deezer
    }

    /// Returns the registry with `entry` added, or replacing an entry with
    /// the same identifier.
    ///
    /// Production registration goes through [`registered_providers`]; this
    /// lets tests inject fault-injecting provider fixtures without another
    /// construction site for the concrete production providers.
    #[must_use]
    pub fn with_entry(mut self, entry: ProviderEntry) -> Self {
        if let Some(existing) = self.entries.iter_mut().find(|item| item.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
        self
    }
}

/// Builds the registered providers: fake (tests and development), file-backed
/// local library (through `index`) and the unofficial Deezer provider (through
/// `credentials` and the injected `deezer_config`).
///
/// Registration is the only place concrete providers are constructed (ADR 0002
/// rule 4). The Deezer provider performs no network request until an operation
/// needs a session.
pub fn registered_providers(
    index: Arc<dyn LibraryIndex>,
    credentials: Arc<dyn CredentialStore>,
    deezer_config: DeezerConfig,
) -> Result<ProviderRegistry, ProviderError> {
    let fake = Arc::new(FakeProvider::new());
    let local = Arc::new(LocalProvider::new(index));
    let deezer = Arc::new(DeezerProvider::new(deezer_config, credentials)?);
    let entries = vec![
        ProviderEntry::new(fake),
        ProviderEntry::new(Arc::clone(&local) as Arc<dyn MusicProvider>),
        ProviderEntry::new(Arc::clone(&deezer) as Arc<dyn MusicProvider>),
    ];
    Ok(ProviderRegistry {
        entries,
        local,
        deezer,
    })
}
