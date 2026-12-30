//! Registration test: the composition root lists the fake and local providers.

#![allow(
    clippy::unwrap_used,
    reason = "test helper opens an in-memory store for the registry fixture"
)]

use std::sync::Arc;

use deezly_app::providers::registered_providers;
use deezly_domain::capability::Support;
use deezly_domain::store::LibraryIndex;
use deezly_store::SqliteStore;

fn memory_index() -> Arc<dyn LibraryIndex> {
    let opened = SqliteStore::open_in_memory().unwrap();
    Arc::new(opened.store)
}

#[test]
fn registry_lists_fake_and_local_providers_once() {
    let providers = registered_providers(memory_index());
    let ids: Vec<&str> = providers.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, ["fake", "local"]);
    for entry in &providers {
        assert_eq!(entry.provider.id(), entry.id);
        assert_ne!(entry.id, "");
    }
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len());
}

#[test]
fn registered_providers_declare_their_capability_profiles() {
    let providers = registered_providers(memory_index());
    let fake = providers[0].provider.capabilities();
    assert_eq!(fake.search, Support::Supported);
    assert_eq!(fake.playlists, Support::Supported);
    assert_eq!(fake.favourites, Support::Supported);
    assert_eq!(fake.authentication, Support::Unsupported);

    let local = providers[1].provider.capabilities();
    assert_eq!(local.search, Support::Supported);
    assert_eq!(local.full_playback, Support::Supported);
    assert_eq!(local.playlists, Support::Unsupported);
    assert_eq!(local.favourites, Support::Unsupported);
    assert_eq!(local.authentication, Support::Unsupported);
    assert_eq!(local.rate_budget, Support::Unsupported);
    assert_eq!(local.qualities.len(), 1);
    assert_eq!(local.qualities[0].id, "local-original");
}
