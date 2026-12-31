//! Unofficial Deezer provider implementation (M3 increment 4).
//!
//! Implements session validation, public catalogue and search, account library
//! operations and the shared rate limiter. Playback resolution, runtime key
//! retrieval, in-memory decryption and listen reporting arrive in increment 5.

use std::fmt;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use deezly_domain::capability::{Capabilities, Support};
use deezly_domain::credential::CredentialStore;
use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{
    Account, Album, Artist, AudioQuality, AuthKind, Playlist, RateBudget, SearchItem, Track,
};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::playlist::validate_title;
use deezly_domain::provider::{AudioSource, MusicProvider};
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::catalogue::{
    CatalogueClient, paginate_local, parse_gateway_playlist, parse_gateway_track, parse_id,
    parse_offset,
};
use crate::config::DeezerConfig;
use crate::error::DeezerError;
use crate::gateway::GatewayClient;
use crate::http::Transport;
use crate::session::{DeezerEntitlement, Session, credential_key, parse_user_data};
use crate::{
    PROVIDER_ID, QUALITY_FLAC, QUALITY_LABEL_BETTER, QUALITY_LABEL_HIFI, QUALITY_LABEL_STANDARD,
    QUALITY_MP3_128, QUALITY_MP3_320, RATE_BUDGET,
};

const PLAYLISTS_CURSOR_PREFIX: &str = "deezer:playlists:";
const FAVOURITES_CURSOR_PREFIX: &str = "deezer:favourites:";

/// Declares the Deezer provider capabilities and quality tiers.
#[must_use]
pub fn declared_capabilities() -> Capabilities {
    Capabilities {
        catalogue: Support::Supported,
        search: Support::Supported,
        full_playback: Support::Supported,
        previews: Support::Unsupported,
        playlists: Support::Supported,
        favourites: Support::Supported,
        lyrics: Support::Unsupported,
        audio_quality: Support::Supported,
        radio: Support::Unsupported,
        pagination: Support::Supported,
        rate_budget: Support::Supported,
        authentication: Support::Supported,
        qualities: vec![
            AudioQuality {
                id: QUALITY_MP3_128.to_owned(),
                label_key: QUALITY_LABEL_STANDARD.to_owned(),
                codec: "mp3".to_owned(),
                lossless: false,
                max_sample_rate_hz: None,
                max_bit_depth: None,
            },
            AudioQuality {
                id: QUALITY_MP3_320.to_owned(),
                label_key: QUALITY_LABEL_BETTER.to_owned(),
                codec: "mp3".to_owned(),
                lossless: false,
                max_sample_rate_hz: None,
                max_bit_depth: None,
            },
            AudioQuality {
                id: QUALITY_FLAC.to_owned(),
                label_key: QUALITY_LABEL_HIFI.to_owned(),
                codec: "flac".to_owned(),
                lossless: true,
                max_sample_rate_hz: Some(192_000),
                max_bit_depth: Some(24),
            },
        ],
        rate_budget_limit: Some(RATE_BUDGET),
        auth_kind: AuthKind::SessionCookie,
    }
}

/// Deezer provider guarded by ADR 0015.
pub struct DeezerProvider {
    config: DeezerConfig,
    credentials: Arc<dyn CredentialStore>,
    transport: Transport,
    session: Mutex<Option<Session>>,
    entitlement: RwLock<Option<DeezerEntitlement>>,
}

impl fmt::Debug for DeezerProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeezerProvider")
            .field("provider_id", &PROVIDER_ID)
            .field("authenticated", &self.is_authenticated())
            .finish_non_exhaustive()
    }
}

impl DeezerProvider {
    /// Creates the provider from its endpoints and credential store.
    pub fn new(
        config: DeezerConfig,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<Self, ProviderError> {
        let transport = Transport::new(&config)?;
        Ok(Self {
            config,
            credentials,
            transport,
            session: Mutex::new(None),
            entitlement: RwLock::new(None),
        })
    }

    /// Returns the current account streaming entitlement, if authenticated.
    #[must_use]
    pub fn entitlement(&self) -> Option<DeezerEntitlement> {
        match self.entitlement.read() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// Returns the quality identifiers allowed by the current entitlement.
    #[must_use]
    pub fn entitled_quality_ids(&self) -> Vec<&'static str> {
        self.entitlement()
            .map_or_else(Vec::new, DeezerEntitlement::quality_ids)
    }

    /// Returns true when an authenticated session is held in memory.
    #[must_use]
    pub fn is_authenticated(&self) -> bool {
        self.entitlement().is_some()
    }

    /// Clears the in-memory session and entitlement (sign-out or expiry).
    ///
    /// The stored credential is left to the application's sign-out service
    /// (M3 increment 6) so a single expiry never deletes another session's data.
    pub async fn clear_session(&self) {
        *self.session.lock().await = None;
        self.store_entitlement(None);
    }

    async fn lock_session<'a>(
        &'a self,
        cancel: &CancellationToken,
    ) -> Result<MutexGuard<'a, Option<Session>>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        tokio::select! {
            guard = self.session.lock() => Ok(guard),
            () = cancel.cancelled() => Err(ProviderError::cancelled()),
        }
    }

    fn store_entitlement(&self, value: Option<DeezerEntitlement>) {
        match self.entitlement.write() {
            Ok(mut guard) => *guard = value,
            Err(poisoned) => *poisoned.into_inner() = value,
        }
    }

    fn load_credential(&self) -> Result<Zeroizing<String>, ProviderError> {
        let loaded = self
            .credentials
            .load(&credential_key())
            .map_err(ProviderError::auth_expired)?;
        let Some(secret) = loaded else {
            return Err(DeezerError::MissingCredential.into_auth());
        };
        let text = std::str::from_utf8(secret.expose())
            .map_err(|_| DeezerError::InvalidCredential.into_auth())?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    async fn open_session(
        &self,
        credential: &str,
        cancel: &CancellationToken,
    ) -> Result<(Session, Account), ProviderError> {
        let mut session = Session::new(credential)?;
        let gateway = GatewayClient::new(&self.config, &self.transport);
        let mut value = gateway.user_data_bootstrap(&mut session, cancel).await?;
        let mut parsed = parse_user_data(&value);
        if parsed.is_none() && session.cookies.len() > 0 {
            value = gateway.user_data_bootstrap(&mut session, cancel).await?;
            parsed = parse_user_data(&value);
        }
        let Some(parsed) = parsed else {
            return Err(DeezerError::AnonymousSession.into_auth());
        };
        if !parsed.offer_paid {
            return Err(ProviderError::unsupported());
        }
        if !parsed.entitlement.has_streaming() {
            return Err(ProviderError::unsupported());
        }
        session.apply_user_data(&parsed);
        let account = Account {
            id: session.user_id.to_string(),
            display_name: session.display_name.clone(),
        };
        Ok((session, account))
    }

    async fn ensure_session(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let mut guard = self.lock_session(cancel).await?;
        if guard.is_some() {
            return Ok(());
        }
        let credential = match self.load_credential() {
            Ok(credential) => credential,
            Err(error) => {
                self.store_entitlement(None);
                return Err(error);
            }
        };
        let opened = self.open_session(credential.as_str(), cancel).await;
        match opened {
            Ok((session, _account)) => {
                let entitlement = session.entitlement;
                *guard = Some(session);
                drop(guard);
                self.store_entitlement(Some(entitlement));
                Ok(())
            }
            Err(error) => {
                self.store_entitlement(None);
                Err(error)
            }
        }
    }

    async fn finish_authenticated<T>(
        &self,
        result: Result<T, ProviderError>,
    ) -> Result<T, ProviderError> {
        if matches!(result, Err(ProviderError::AuthExpired(_))) {
            self.clear_session().await;
        }
        result
    }

    async fn fetch_playlists(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<Vec<Playlist>, ProviderError> {
        let gateway = GatewayClient::new(&self.config, &self.transport);
        let value = gateway.account_playlists(session, cancel).await?;
        let items = value
            .pointer("/results/TAB/playlists/data")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                DeezerError::Shape {
                    field: "results.TAB.playlists.data",
                }
                .into_invalid()
            })?;
        items.iter().map(parse_gateway_playlist).collect()
    }

    async fn fetch_favourites(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<Vec<Track>, ProviderError> {
        let loved_tracks_id = session
            .loved_tracks_id
            .ok_or_else(|| DeezerError::FavouritesUnavailable.into_unavailable())?;
        let gateway = GatewayClient::new(&self.config, &self.transport);
        let value = gateway
            .loved_track_songs(session, loved_tracks_id, cancel)
            .await?;
        let items = value
            .get("results")
            .and_then(|results| results.get("data"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                DeezerError::Shape {
                    field: "results.data",
                }
                .into_invalid()
            })?;
        items.iter().map(parse_gateway_track).collect()
    }
}

#[async_trait]
impl MusicProvider for DeezerProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capabilities(&self) -> Capabilities {
        declared_capabilities()
    }

    fn rate_budget(&self) -> Option<RateBudget> {
        Some(RATE_BUDGET)
    }

    async fn authenticate(
        &self,
        credential: &str,
        cancel: &CancellationToken,
    ) -> Result<Account, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let outcome = self.open_session(credential, cancel).await;
        match outcome {
            Ok((session, account)) => {
                let entitlement = session.entitlement;
                *self.lock_session(cancel).await? = Some(session);
                self.store_entitlement(Some(entitlement));
                Ok(account)
            }
            Err(error) => {
                self.clear_session().await;
                Err(error)
            }
        }
    }

    async fn account(&self, cancel: &CancellationToken) -> Result<Account, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        {
            let guard = self.lock_session(cancel).await?;
            if let Some(session) = guard.as_ref() {
                return Ok(Account {
                    id: session.user_id.to_string(),
                    display_name: session.display_name.clone(),
                });
            }
        }
        self.ensure_session(cancel).await?;
        let guard = self.lock_session(cancel).await?;
        guard.as_ref().map_or_else(
            || Err(DeezerError::AnonymousSession.into_auth()),
            |session| {
                Ok(Account {
                    id: session.user_id.to_string(),
                    display_name: session.display_name.clone(),
                })
            },
        )
    }

    async fn search(
        &self,
        query: &str,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<SearchItem>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let client = CatalogueClient::new(&self.config, &self.transport);
        client.search(query, cursor, cancel).await
    }

    async fn artist(
        &self,
        id: &ArtistId,
        cancel: &CancellationToken,
    ) -> Result<Artist, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        CatalogueClient::new(&self.config, &self.transport)
            .artist(id, cancel)
            .await
    }

    async fn album(
        &self,
        id: &AlbumId,
        cancel: &CancellationToken,
    ) -> Result<Album, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        CatalogueClient::new(&self.config, &self.transport)
            .album(id, cancel)
            .await
    }

    async fn track(
        &self,
        id: &TrackId,
        cancel: &CancellationToken,
    ) -> Result<Track, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        CatalogueClient::new(&self.config, &self.transport)
            .track(id, cancel)
            .await
    }

    async fn playlist(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        CatalogueClient::new(&self.config, &self.transport)
            .playlist(id, cancel)
            .await
    }

    async fn playlist_tracks(
        &self,
        id: &PlaylistId,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        CatalogueClient::new(&self.config, &self.transport)
            .playlist_tracks(id, cursor, cancel)
            .await
    }

    async fn account_playlists(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Playlist>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        parse_offset(cursor.as_ref(), PLAYLISTS_CURSOR_PREFIX)?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => match self.fetch_playlists(session, cancel).await {
                    Ok(items) => paginate_local(&items, cursor.as_ref(), PLAYLISTS_CURSOR_PREFIX),
                    Err(error) => Err(error),
                },
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn playlist_create(
        &self,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let title = validate_title(title).map_err(ProviderError::invalid_content)?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => {
                    let gateway = GatewayClient::new(&self.config, &self.transport);
                    gateway
                        .playlist_create(session, &title, cancel)
                        .await
                        .map(|id| Playlist {
                            id: PlaylistId::new(id.to_string()),
                            title: title.clone(),
                            description: None,
                            track_count: Some(0),
                        })
                }
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn playlist_update(
        &self,
        id: &PlaylistId,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<Playlist, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let playlist_id = parse_id(id.as_str(), "playlist")?;
        let title = validate_title(title).map_err(ProviderError::invalid_content)?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => {
                    let gateway = GatewayClient::new(&self.config, &self.transport);
                    gateway
                        .playlist_update(session, playlist_id, &title, cancel)
                        .await
                        .map(|()| Playlist {
                            id: id.clone(),
                            title: title.clone(),
                            description: None,
                            track_count: None,
                        })
                }
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn playlist_delete(
        &self,
        id: &PlaylistId,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let playlist_id = parse_id(id.as_str(), "playlist")?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => {
                    let gateway = GatewayClient::new(&self.config, &self.transport);
                    gateway.playlist_delete(session, playlist_id, cancel).await
                }
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn favourites(
        &self,
        cursor: Option<Cursor>,
        cancel: &CancellationToken,
    ) -> Result<Page<Track>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        parse_offset(cursor.as_ref(), FAVOURITES_CURSOR_PREFIX)?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => match self.fetch_favourites(session, cancel).await {
                    Ok(items) => paginate_local(&items, cursor.as_ref(), FAVOURITES_CURSOR_PREFIX),
                    Err(error) => Err(error),
                },
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn set_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let track = parse_id(track_id.as_str(), "track")?;
        self.ensure_session(cancel).await?;
        let outcome = {
            let mut guard = self.lock_session(cancel).await?;
            match guard.as_mut() {
                Some(session) => {
                    let gateway = GatewayClient::new(&self.config, &self.transport);
                    gateway
                        .favorite_song(session, favourite, track, cancel)
                        .await
                }
                None => Err(DeezerError::AnonymousSession.into_auth()),
            }
        };
        self.finish_authenticated(outcome).await
    }

    async fn resolve_audio(
        &self,
        track_id: &TrackId,
        quality: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AudioSource, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        parse_id(track_id.as_str(), "track")?;
        if let Some(requested) = quality
            && !matches!(requested, QUALITY_MP3_128 | QUALITY_MP3_320 | QUALITY_FLAC)
        {
            return Err(DeezerError::InvalidIdentifier { entity: "quality" }.into_invalid());
        }
        Err(DeezerError::PlaybackNotEnabled.into_unavailable())
    }

    async fn lyrics(
        &self,
        _track_id: &TrackId,
        _cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::unsupported())
    }
}
