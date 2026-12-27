//! Registration test: the composition root lists the fake and local providers.

use deezly_app::providers::registered_providers;
use deezly_domain::capability::Support;

#[test]
fn registry_lists_fake_and_local_providers_once() {
    let providers = registered_providers();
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
    let providers = registered_providers();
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
}
