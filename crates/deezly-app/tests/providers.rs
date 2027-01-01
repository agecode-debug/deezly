//! Registration and presentation tests: the composition root lists the fake,
//! local and Deezer providers with their capability profiles.

#![allow(
    clippy::unwrap_used,
    reason = "test helper opens an in-memory store for the registry fixture"
)]

mod support;

use std::sync::Arc;

use deezly_app::presentation::{
    Action, ActionState, REASON_QUALITY_NOT_ENTITLED, REASON_UNSUPPORTED, action_state,
    error_message_key, provider_presentation,
};
use deezly_app::providers::registered_providers;
use deezly_domain::capability::Support;
use deezly_domain::credential::CredentialStore;
use deezly_domain::error::ProviderErrorKind;
use deezly_domain::model::AuthKind;
use deezly_domain::provider::MusicProvider;
use deezly_domain::store::LibraryIndex;
use deezly_keychain::MemoryCredentialStore;
use deezly_provider_deezer::DeezerEntitlement;
use deezly_store::SqliteStore;
use support::TestHarness;

fn memory_index() -> Arc<dyn LibraryIndex> {
    let opened = SqliteStore::open_in_memory().unwrap();
    Arc::new(opened.store)
}

fn memory_credentials() -> Arc<dyn CredentialStore> {
    Arc::new(MemoryCredentialStore::new())
}

#[test]
fn registry_lists_fake_local_and_deezer_providers_once() {
    let index = memory_index();
    let credentials = memory_credentials();
    let registry = registered_providers(index, credentials, TestHarness::new(64).config).unwrap();
    let ids: Vec<&str> = registry
        .entries()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(ids, ["fake", "local", "deezer"]);
    for entry in registry.entries() {
        assert_eq!(entry.provider.id(), entry.id);
        assert_ne!(entry.id, "");
        assert!(registry.entry(&entry.id).is_some());
    }
    assert_eq!(registry.local().id(), "local");
    assert_eq!(registry.deezer().id(), "deezer");
    assert!(registry.entry("missing").is_none());
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len());
}

#[test]
fn registered_providers_declare_their_capability_profiles() {
    let registry = registered_providers(
        memory_index(),
        memory_credentials(),
        TestHarness::new(64).config,
    )
    .unwrap();

    let fake = registry.entry("fake").unwrap().provider.capabilities();
    assert_eq!(fake.search, Support::Supported);
    assert_eq!(fake.playlists, Support::Supported);
    assert_eq!(fake.favourites, Support::Supported);
    assert_eq!(fake.authentication, Support::Unsupported);

    let local = registry.entry("local").unwrap().provider.capabilities();
    assert_eq!(local.search, Support::Supported);
    assert_eq!(local.full_playback, Support::Supported);
    assert_eq!(local.playlists, Support::Unsupported);
    assert_eq!(local.favourites, Support::Unsupported);
    assert_eq!(local.authentication, Support::Unsupported);
    assert_eq!(local.rate_budget, Support::Unsupported);
    assert_eq!(local.qualities.len(), 1);
    assert_eq!(local.qualities[0].id, "local-original");

    let deezer = registry.entry("deezer").unwrap().provider.capabilities();
    assert_eq!(deezer.catalogue, Support::Supported);
    assert_eq!(deezer.search, Support::Supported);
    assert_eq!(deezer.full_playback, Support::Supported);
    assert_eq!(deezer.playlists, Support::Supported);
    assert_eq!(deezer.favourites, Support::Supported);
    assert_eq!(deezer.audio_quality, Support::Supported);
    assert_eq!(deezer.pagination, Support::Supported);
    assert_eq!(deezer.rate_budget, Support::Supported);
    assert_eq!(deezer.authentication, Support::Supported);
    assert_eq!(deezer.previews, Support::Unsupported);
    assert_eq!(deezer.lyrics, Support::Unsupported);
    assert_eq!(deezer.radio, Support::Unsupported);
    assert_eq!(deezer.auth_kind, AuthKind::SessionCookie);
    assert_eq!(deezer.qualities.len(), 3);
    assert_eq!(deezer.qualities[0].id, "MP3_128");
    assert_eq!(deezer.qualities[1].id, "MP3_320");
    assert_eq!(deezer.qualities[2].id, "FLAC");
    assert!(deezer.qualities[2].lossless);
    assert_eq!(
        deezer.rate_budget_limit,
        Some(deezly_domain::model::RateBudget {
            sustained_per_second: 1,
            burst: 5
        })
    );
}

#[test]
fn deezer_profile_presentation_reflects_entitlement_and_hides_unsupported_actions() {
    let registry = registered_providers(
        memory_index(),
        memory_credentials(),
        TestHarness::new(64).config,
    )
    .unwrap();
    let capabilities = registry.deezer().capabilities();
    let entitlement = DeezerEntitlement {
        web_streaming: true,
        web_hq: false,
        web_lossless: true,
    };
    let entitled = entitlement.quality_ids();
    assert_eq!(entitled, ["MP3_128", "FLAC"]);
    let presentation = provider_presentation(&capabilities, &entitled);

    let action = |wanted: Action| {
        presentation
            .actions
            .iter()
            .find(|(candidate, _)| *candidate == wanted)
            .map(|(_, state)| *state)
            .unwrap()
    };
    for enabled in [
        Action::Search,
        Action::PlayFullTrack,
        Action::ManagePlaylists,
        Action::ToggleFavourite,
        Action::ChangeAudioQuality,
        Action::Authenticate,
    ] {
        assert_eq!(action(enabled), ActionState::Enabled, "{enabled:?}");
    }
    for hidden in [Action::PlayPreview, Action::ShowLyrics, Action::StartRadio] {
        assert_eq!(
            action(hidden),
            ActionState::Hidden {
                reason_key: REASON_UNSUPPORTED
            },
            "{hidden:?}"
        );
    }
    assert_eq!(
        action_state(&capabilities, Action::PlayFullTrack),
        ActionState::Enabled
    );

    let quality = |id: &str| {
        presentation
            .qualities
            .iter()
            .find(|option| option.quality.id == id)
            .map(|option| option.state)
            .unwrap()
    };
    assert_eq!(quality("MP3_128"), ActionState::Enabled);
    assert_eq!(
        quality("MP3_320"),
        ActionState::Hidden {
            reason_key: REASON_QUALITY_NOT_ENTITLED
        }
    );
    assert_eq!(quality("FLAC"), ActionState::Enabled);

    let none = provider_presentation(&capabilities, &[]);
    assert!(none.qualities.iter().all(|option| {
        option.state
            == ActionState::Hidden {
                reason_key: REASON_QUALITY_NOT_ENTITLED,
            }
    }));

    assert_eq!(
        error_message_key(ProviderErrorKind::AuthExpired),
        "error.auth_expired"
    );
    assert_eq!(
        error_message_key(ProviderErrorKind::Unsupported),
        "error.unsupported"
    );
}
