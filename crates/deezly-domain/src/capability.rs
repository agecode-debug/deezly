//! Capability model shared by every provider (REQ-105, REQ-106, ADR 0006).

use serde::{Deserialize, Serialize};

use crate::model::{AudioQuality, AuthKind, RateBudget};

/// Condition attached to a capability that is not always available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    /// Requires a subscription tier.
    SubscriptionTier,
    /// Requires a server-side capability.
    ServerCapability,
}

/// Support level declared by a provider for one capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// The capability is supported.
    Supported,
    /// The capability is not supported.
    Unsupported,
    /// The capability depends on a condition.
    Conditional(Condition),
}

impl Support {
    /// Returns true when the capability is supported unconditionally.
    #[must_use]
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::Supported)
    }

    /// Returns true when the capability is unsupported.
    #[must_use]
    pub const fn is_unsupported(self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Capabilities declared by a provider (the fixed twelve of REQ-105).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Catalogue metadata (artist, album, track, playlist).
    pub catalogue: Support,
    /// Search.
    pub search: Support,
    /// Full-track playback.
    pub full_playback: Support,
    /// Previews.
    pub previews: Support,
    /// Account playlists.
    pub playlists: Support,
    /// Account favourites.
    pub favourites: Support,
    /// Lyrics.
    pub lyrics: Support,
    /// Audio quality options.
    pub audio_quality: Support,
    /// Radio, Mix, or Flow.
    pub radio: Support,
    /// Cursor pagination.
    pub pagination: Support,
    /// Request rate budget.
    pub rate_budget: Support,
    /// Authentication.
    pub authentication: Support,
    /// Declared audio qualities, in preference order.
    pub qualities: Vec<AudioQuality>,
    /// Rate budget when `rate_budget` is supported.
    pub rate_budget_limit: Option<RateBudget>,
    /// Authentication mechanism when `authentication` is supported.
    pub auth_kind: AuthKind,
}

impl Capabilities {
    /// Returns capabilities where every capability is unsupported.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            catalogue: Support::Unsupported,
            search: Support::Unsupported,
            full_playback: Support::Unsupported,
            previews: Support::Unsupported,
            playlists: Support::Unsupported,
            favourites: Support::Unsupported,
            lyrics: Support::Unsupported,
            audio_quality: Support::Unsupported,
            radio: Support::Unsupported,
            pagination: Support::Unsupported,
            rate_budget: Support::Unsupported,
            authentication: Support::Unsupported,
            qualities: Vec::new(),
            rate_budget_limit: None,
            auth_kind: AuthKind::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_helpers_match_the_variant() {
        assert!(Support::Supported.is_supported());
        assert!(!Support::Supported.is_unsupported());
        assert!(Support::Unsupported.is_unsupported());
        assert!(!Support::Unsupported.is_supported());
        let conditional = Support::Conditional(Condition::SubscriptionTier);
        assert!(!conditional.is_supported());
        assert!(!conditional.is_unsupported());
    }

    #[test]
    fn none_declares_every_capability_unsupported() {
        let capabilities = Capabilities::none();
        let all = [
            capabilities.catalogue,
            capabilities.search,
            capabilities.full_playback,
            capabilities.previews,
            capabilities.playlists,
            capabilities.favourites,
            capabilities.lyrics,
            capabilities.audio_quality,
            capabilities.radio,
            capabilities.pagination,
            capabilities.rate_budget,
            capabilities.authentication,
        ];
        assert!(all.iter().all(|support| support.is_unsupported()));
        assert_eq!(capabilities.qualities.len(), 0);
        assert!(capabilities.rate_budget_limit.is_none());
        assert_eq!(capabilities.auth_kind, AuthKind::None);
    }

    #[test]
    fn capabilities_round_trip_through_json() {
        let capabilities = Capabilities {
            search: Support::Supported,
            audio_quality: Support::Conditional(Condition::SubscriptionTier),
            auth_kind: AuthKind::SessionCookie,
            ..Capabilities::none()
        };
        let json = serde_json::to_string(&capabilities).unwrap();
        let back: Capabilities = serde_json::from_str(&json).unwrap();
        assert_eq!(back, capabilities);
    }
}
