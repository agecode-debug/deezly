//! Provider-agnostic presentation logic derived only from domain capabilities
//! and errors (REQ-103, REQ-106, REQ-307, REQ-705).
//!
//! The interface never matches on provider names or concrete providers: it
//! reads [`ActionState`] values and localisation keys from this module.

use deezly_domain::capability::{Capabilities, Condition, Support};
use deezly_domain::error::ProviderErrorKind;
use deezly_domain::model::AudioQuality;

/// Localisation key: the provider does not support this capability.
pub const REASON_UNSUPPORTED: &str = "reason.unsupported";
/// Localisation key: a subscription is required for this capability.
pub const REASON_SUBSCRIPTION_REQUIRED: &str = "reason.subscription_required";
/// Localisation key: the server does not provide this capability.
pub const REASON_SERVER_CAPABILITY: &str = "reason.server_capability";
/// Localisation key: the listener is not entitled to this quality tier.
pub const REASON_QUALITY_NOT_ENTITLED: &str = "reason.quality_not_entitled";

/// Localisation key for a network error.
pub const ERROR_KEY_NETWORK: &str = "error.network";
/// Localisation key for an expired or invalid session.
pub const ERROR_KEY_AUTH_EXPIRED: &str = "error.auth_expired";
/// Localisation key for a rate limit or quota error.
pub const ERROR_KEY_RATE_LIMITED: &str = "error.rate_limited";
/// Localisation key for an unavailable resource or service.
pub const ERROR_KEY_UNAVAILABLE: &str = "error.unavailable";
/// Localisation key for an unsupported capability or operation.
pub const ERROR_KEY_UNSUPPORTED: &str = "error.unsupported";
/// Localisation key for malformed or undecodable content.
pub const ERROR_KEY_INVALID_CONTENT: &str = "error.invalid_content";
/// Localisation key for a local store failure.
pub const ERROR_KEY_STORE: &str = "error.store";
/// Localisation key for a credential store failure.
pub const ERROR_KEY_CREDENTIAL: &str = "error.credential";
/// Localisation key for a rejected setting value.
pub const ERROR_KEY_SETTING_INVALID: &str = "error.setting_invalid";
/// Localisation key for an out-of-range queue operation.
pub const ERROR_KEY_QUEUE_INDEX: &str = "error.queue_index";
/// Localisation key for an unknown or unregistered provider.
pub const ERROR_KEY_PROVIDER_UNAVAILABLE: &str = "error.provider_unavailable";

/// User-facing actions whose availability depends on declared capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Search the catalogue.
    Search,
    /// Play a full track.
    PlayFullTrack,
    /// Play a preview clip.
    PlayPreview,
    /// Manage playlists.
    ManagePlaylists,
    /// Add or remove a favourite.
    ToggleFavourite,
    /// Show lyrics.
    ShowLyrics,
    /// Change the audio quality.
    ChangeAudioQuality,
    /// Start a radio, mix, or flow.
    StartRadio,
    /// Sign in or manage the session.
    Authenticate,
}

impl Action {
    /// All actions in display order.
    pub const ALL: [Self; 9] = [
        Self::Search,
        Self::PlayFullTrack,
        Self::PlayPreview,
        Self::ManagePlaylists,
        Self::ToggleFavourite,
        Self::ShowLyrics,
        Self::ChangeAudioQuality,
        Self::StartRadio,
        Self::Authenticate,
    ];
}

/// Availability of an action derived from its capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionState {
    /// The action is available.
    Enabled,
    /// The action stays visible but disabled, with a localisation-key reason.
    Disabled {
        /// Localisation key explaining why the action is disabled.
        reason_key: &'static str,
    },
    /// The action is hidden, with a localisation-key explanation.
    Hidden {
        /// Localisation key explaining why the action is hidden.
        reason_key: &'static str,
    },
}

/// A declared quality tier with its availability for the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityOption {
    /// Declared quality tier.
    pub quality: AudioQuality,
    /// Whether the listener may select it, or why it is hidden.
    pub state: ActionState,
}

/// Complete presentation data for a provider profile: action availability and
/// quality options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderPresentation {
    /// Every action with its availability, in [`Action::ALL`] order.
    pub actions: Vec<(Action, ActionState)>,
    /// Declared quality tiers with their availability.
    pub qualities: Vec<QualityOption>,
}

/// Returns the availability of `action` for the given capabilities.
///
/// An unsupported capability hides the action with [`REASON_UNSUPPORTED`]; a
/// conditional capability disables it with the matching condition reason
/// (REQ-307).
#[must_use]
pub const fn action_state(capabilities: &Capabilities, action: Action) -> ActionState {
    match support_for(capabilities, action) {
        Support::Supported => ActionState::Enabled,
        Support::Unsupported => ActionState::Hidden {
            reason_key: REASON_UNSUPPORTED,
        },
        Support::Conditional(Condition::SubscriptionTier) => ActionState::Disabled {
            reason_key: REASON_SUBSCRIPTION_REQUIRED,
        },
        Support::Conditional(Condition::ServerCapability) => ActionState::Disabled {
            reason_key: REASON_SERVER_CAPABILITY,
        },
    }
}

/// Returns every action paired with its availability, in [`Action::ALL`] order.
#[must_use]
pub fn action_availability(capabilities: &Capabilities) -> Vec<(Action, ActionState)> {
    Action::ALL
        .into_iter()
        .map(|action| (action, action_state(capabilities, action)))
        .collect()
}

/// Builds the presentation data for a provider profile from its declared
/// capabilities and entitled quality identifiers, without naming any concrete
/// provider (REQ-103, REQ-106, REQ-307).
#[must_use]
pub fn provider_presentation(
    capabilities: &Capabilities,
    entitled_quality_ids: &[&str],
) -> ProviderPresentation {
    ProviderPresentation {
        actions: action_availability(capabilities),
        qualities: visible_qualities(capabilities, entitled_quality_ids),
    }
}

/// Returns the quality options for the listener.
///
/// When audio quality is not supported, no option is returned; the
/// interface explains the hidden quality action through [`action_state`].
/// Every declared quality is returned: entitled tiers are [`ActionState::Enabled`],
/// and declared tiers the listener is not entitled to are
/// [`ActionState::Hidden`] with [`REASON_QUALITY_NOT_ENTITLED`] so their
/// absence can be explained (REQ-307). A declared tier is never dropped
/// without a reason.
#[must_use]
pub fn visible_qualities(
    capabilities: &Capabilities,
    entitled_quality_ids: &[&str],
) -> Vec<QualityOption> {
    if !capabilities.audio_quality.is_supported() {
        return Vec::new();
    }
    capabilities
        .qualities
        .iter()
        .map(|quality| {
            let state = if entitled_quality_ids.contains(&quality.id.as_str()) {
                ActionState::Enabled
            } else {
                ActionState::Hidden {
                    reason_key: REASON_QUALITY_NOT_ENTITLED,
                }
            };
            QualityOption {
                quality: quality.clone(),
                state,
            }
        })
        .collect()
}

/// Maps a [`ProviderErrorKind`] to its localisation key; human provider text
/// is never shown raw (ADR 0006, REQ-705).
#[must_use]
pub const fn error_message_key(kind: ProviderErrorKind) -> &'static str {
    match kind {
        ProviderErrorKind::Network => ERROR_KEY_NETWORK,
        ProviderErrorKind::AuthExpired => ERROR_KEY_AUTH_EXPIRED,
        ProviderErrorKind::RateLimited => ERROR_KEY_RATE_LIMITED,
        ProviderErrorKind::Unavailable => ERROR_KEY_UNAVAILABLE,
        ProviderErrorKind::Unsupported => ERROR_KEY_UNSUPPORTED,
        ProviderErrorKind::InvalidContent => ERROR_KEY_INVALID_CONTENT,
    }
}

const fn support_for(capabilities: &Capabilities, action: Action) -> Support {
    match action {
        Action::Search => capabilities.search,
        Action::PlayFullTrack => capabilities.full_playback,
        Action::PlayPreview => capabilities.previews,
        Action::ManagePlaylists => capabilities.playlists,
        Action::ToggleFavourite => capabilities.favourites,
        Action::ShowLyrics => capabilities.lyrics,
        Action::ChangeAudioQuality => capabilities.audio_quality,
        Action::StartRadio => capabilities.radio,
        Action::Authenticate => capabilities.authentication,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_domain::provider::MusicProvider;
    use deezly_provider_fake::FakeProvider;

    fn capabilities_of(provider: &dyn MusicProvider) -> Capabilities {
        provider.capabilities()
    }

    #[test]
    fn fake_capabilities_enable_and_hide_actions() {
        let capabilities = capabilities_of(&FakeProvider::new());
        let availability = action_availability(&capabilities);
        assert_eq!(availability.len(), Action::ALL.len());
        let state = |action: Action| action_state(&capabilities, action);
        assert_eq!(state(Action::Search), ActionState::Enabled);
        assert_eq!(state(Action::PlayFullTrack), ActionState::Enabled);
        assert_eq!(state(Action::ManagePlaylists), ActionState::Enabled);
        assert_eq!(state(Action::ToggleFavourite), ActionState::Enabled);
        assert_eq!(state(Action::ChangeAudioQuality), ActionState::Enabled);
        assert_eq!(
            state(Action::PlayPreview),
            ActionState::Hidden {
                reason_key: REASON_UNSUPPORTED
            }
        );
        assert_eq!(
            state(Action::ShowLyrics),
            ActionState::Hidden {
                reason_key: REASON_UNSUPPORTED
            }
        );
        assert_eq!(
            state(Action::StartRadio),
            ActionState::Hidden {
                reason_key: REASON_UNSUPPORTED
            }
        );
        assert_eq!(
            state(Action::Authenticate),
            ActionState::Hidden {
                reason_key: REASON_UNSUPPORTED
            }
        );
    }

    #[test]
    fn local_capabilities_hide_account_actions_with_reason() {
        let capabilities = deezly_provider_local::declared_capabilities();
        let state = |action: Action| action_state(&capabilities, action);
        assert_eq!(state(Action::Search), ActionState::Enabled);
        assert_eq!(state(Action::PlayFullTrack), ActionState::Enabled);
        assert_eq!(state(Action::ChangeAudioQuality), ActionState::Enabled);
        for hidden in [
            Action::PlayPreview,
            Action::ManagePlaylists,
            Action::ToggleFavourite,
            Action::ShowLyrics,
            Action::StartRadio,
            Action::Authenticate,
        ] {
            assert_eq!(
                state(hidden),
                ActionState::Hidden {
                    reason_key: REASON_UNSUPPORTED
                },
                "{hidden:?}"
            );
        }
    }

    #[test]
    fn conditional_capabilities_disable_actions_with_condition_reason() {
        let mut capabilities = Capabilities::none();
        capabilities.search = Support::Conditional(Condition::SubscriptionTier);
        capabilities.radio = Support::Conditional(Condition::ServerCapability);
        assert_eq!(
            action_state(&capabilities, Action::Search),
            ActionState::Disabled {
                reason_key: REASON_SUBSCRIPTION_REQUIRED
            }
        );
        assert_eq!(
            action_state(&capabilities, Action::StartRadio),
            ActionState::Disabled {
                reason_key: REASON_SERVER_CAPABILITY
            }
        );
    }

    #[test]
    fn qualities_are_filtered_by_capability_and_entitlement() {
        let fake = capabilities_of(&FakeProvider::new());
        let entitled = visible_qualities(&fake, &["fake-standard"]);
        assert_eq!(entitled.len(), 1);
        assert_eq!(entitled[0].quality.id, "fake-standard");
        assert_eq!(entitled[0].state, ActionState::Enabled);

        let unentitled = visible_qualities(&fake, &[]);
        assert_eq!(unentitled.len(), 1);
        assert_eq!(
            unentitled[0].state,
            ActionState::Hidden {
                reason_key: REASON_QUALITY_NOT_ENTITLED
            }
        );

        let local = deezly_provider_local::declared_capabilities();
        let local_entitled = visible_qualities(&local, &["local-original"]);
        assert_eq!(local_entitled.len(), 1);
        assert_eq!(local_entitled[0].quality.id, "local-original");
        assert_eq!(local_entitled[0].state, ActionState::Enabled);

        let mut unsupported = local;
        unsupported.audio_quality = Support::Unsupported;
        assert_eq!(
            visible_qualities(&unsupported, &["local-original"]).len(),
            0
        );
    }

    #[test]
    fn every_error_kind_maps_to_a_distinct_localisation_key() {
        let cases = [
            (ProviderErrorKind::Network, ERROR_KEY_NETWORK),
            (ProviderErrorKind::AuthExpired, ERROR_KEY_AUTH_EXPIRED),
            (ProviderErrorKind::RateLimited, ERROR_KEY_RATE_LIMITED),
            (ProviderErrorKind::Unavailable, ERROR_KEY_UNAVAILABLE),
            (ProviderErrorKind::Unsupported, ERROR_KEY_UNSUPPORTED),
            (ProviderErrorKind::InvalidContent, ERROR_KEY_INVALID_CONTENT),
        ];
        let mut keys = std::collections::HashSet::new();
        for (kind, expected) in cases {
            assert_eq!(error_message_key(kind), expected);
            assert!(keys.insert(expected));
        }
        assert_eq!(keys.len(), cases.len());
    }
}
