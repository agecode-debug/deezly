//! Provider registry: the single construction site for concrete providers
//! (ADR 0002 rule 4, REQ-102).

use std::fmt;
use std::sync::Arc;

use deezly_domain::provider::MusicProvider;
use deezly_provider_fake::FakeProvider;
use deezly_provider_local::FixtureProvider;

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

/// Returns the registered providers in display order.
///
/// Registration is the only place concrete providers are named (ADR 0002
/// rule 4): adding a provider adds its crate, one dependency line in
/// `deezly-app/Cargo.toml`, and one entry in this list. The fake provider
/// serves tests and development; the local fixture provider is the M2 test
/// double replaced by the file-backed provider at M3.
#[must_use]
pub fn registered_providers() -> Vec<ProviderEntry> {
    vec![
        ProviderEntry::new(Arc::new(FakeProvider::new())),
        ProviderEntry::new(Arc::new(FixtureProvider::new())),
    ]
}
