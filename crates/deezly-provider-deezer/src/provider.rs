//! Unofficial Deezer provider implementation (M3 increments 4 and 5).
//!
//! Implements session validation, public catalogue and search, account library
//! operations, the shared rate limiter, media resolution, runtime key handling,
//! in-memory decryption and listen reporting.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use deezly_domain::capability::{Capabilities, Support};
use deezly_domain::credential::{CredentialStore, SecretBytes};
use deezly_domain::error::ProviderError;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{
    Account, Album, Artist, AudioQuality, AuthKind, Playlist, RateBudget, SearchItem, Track,
};
use deezly_domain::page::{Cursor, Page};
use deezly_domain::playlist::validate_title;
use deezly_domain::provider::{AudioReader, AudioSource, MusicProvider};
use serde_json::Value;
use tokio::sync::{MutexGuard, Semaphore};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::catalogue::{
    CatalogueClient, paginate_local, parse_gateway_playlist, parse_gateway_track, parse_id,
    parse_offset,
};
use crate::config::DeezerConfig;
use crate::crypto::{BLOCK_SIZE, MAX_CHUNK_BYTES, decrypt_striped, derive_track_key};
use crate::error::DeezerError;
use crate::gateway::GatewayClient;
use crate::http::Transport;
use crate::key::RuntimeKeyClient;
use crate::media::{
    LISTEN_REPORT_THRESHOLD_BYTES, MAX_CDN_REQUESTS_IN_FLIGHT, MediaPlayback, MediaTokens,
};
use crate::session::{DeezerEntitlement, Session, SessionState, credential_key, parse_user_data};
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
    transport: Arc<Transport>,
    state: Arc<SessionState>,
    cdn_permits: Arc<Semaphore>,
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
        let transport = Arc::new(Transport::new(&config)?);
        Ok(Self {
            config,
            credentials,
            transport,
            state: Arc::new(SessionState::new()),
            cdn_permits: Arc::new(Semaphore::new(MAX_CDN_REQUESTS_IN_FLIGHT)),
        })
    }

    /// Returns the current account streaming entitlement, if authenticated.
    #[must_use]
    pub fn entitlement(&self) -> Option<DeezerEntitlement> {
        self.state.entitlement()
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
        self.state.clear().await;
    }

    /// Sets the runtime master key for the current session only (16 bytes).
    ///
    /// The key is held in `SecretBytes`, never persisted or logged, and is
    /// dropped when the session expires or is cleared. A manual key replaces
    /// the lazy runtime fetch for this session. When no session is open yet,
    /// the stored credential opens it first; an anonymous provider (no stored
    /// credential) is refused with `AuthExpired` before any network call.
    pub async fn set_session_key(
        &self,
        key: &[u8],
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        if key.len() != 16 {
            return Err(DeezerError::InvalidSessionKey.into_invalid());
        }
        self.ensure_session(cancel).await?;
        let mut guard = self.lock_session(cancel).await?;
        let Some(session) = guard.as_mut() else {
            return Err(DeezerError::AnonymousSession.into_auth());
        };
        session.master_key = Some(SecretBytes::new(key.to_vec()));
        drop(guard);
        Ok(())
    }

    async fn lock_session<'a>(
        &'a self,
        cancel: &CancellationToken,
    ) -> Result<MutexGuard<'a, Option<Session>>, ProviderError> {
        self.state.lock(cancel).await
    }

    fn store_entitlement(&self, value: Option<DeezerEntitlement>) {
        self.state.store_entitlement(value);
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
        let track = parse_id(track_id.as_str(), "track")?;
        if let Some(requested) = quality
            && !matches!(requested, QUALITY_MP3_128 | QUALITY_MP3_320 | QUALITY_FLAC)
        {
            return Err(DeezerError::InvalidIdentifier { entity: "quality" }.into_invalid());
        }
        self.ensure_session(cancel).await?;
        let needs_key = {
            let guard = self.lock_session(cancel).await?;
            let Some(session) = guard.as_ref() else {
                return Err(DeezerError::AnonymousSession.into_auth());
            };
            let _ = choose_quality(session.entitlement, quality)?;
            if session.license_token.is_none() {
                return Err(DeezerError::LicenseUnavailable.into_unavailable());
            }
            let needs_key = session.master_key.is_none();
            drop(guard);
            needs_key
        };
        let pre_fetched_key = if needs_key {
            Some(
                RuntimeKeyClient::new(&self.config, &self.transport)
                    .fetch(cancel)
                    .await?,
            )
        } else {
            None
        };
        let prepared = {
            let mut guard = self.lock_session(cancel).await?;
            let Some(session) = guard.as_mut() else {
                return Err(DeezerError::AnonymousSession.into_auth());
            };
            let chosen = choose_quality(session.entitlement, quality)?;
            let Some(license) = session.license_token.as_ref() else {
                return Err(DeezerError::LicenseUnavailable.into_unavailable());
            };
            let license_token = SecretBytes::new(license.expose().to_vec());
            let master_key = if let Some(key) = &session.master_key {
                SecretBytes::new(key.expose().to_vec())
            } else if let Some(fetched) = pre_fetched_key {
                let copy = SecretBytes::new(fetched.expose().to_vec());
                session.master_key = Some(fetched);
                copy
            } else {
                return Err(DeezerError::KeyUnavailable.into_unavailable());
            };
            let gateway = GatewayClient::new(&self.config, &self.transport);
            let result = match gateway.song_data(session, track, cancel).await {
                Ok(track_token) => Ok((license_token, track_token, master_key, chosen)),
                Err(error) => Err(error),
            };
            drop(guard);
            result
        };
        let (license_token, track_token, master_key, chosen) = match prepared {
            Ok(values) => values,
            Err(error) => return self.finish_authenticated(Err(error)).await,
        };
        let track_key = derive_track_key(&track.to_string(), &master_key)?;
        let playback = Arc::new(MediaPlayback::new(
            self.config.clone(),
            Arc::clone(&self.transport),
            Arc::clone(&self.state),
            Arc::clone(&self.cdn_permits),
            track,
            MediaTokens {
                license_token,
                track_token,
                format: chosen.to_owned(),
            },
        ));
        let mut source = playback.resolve_grant(cancel).await?;
        let total = playback.probe_length(&mut source, cancel).await?;
        let codec = if chosen == QUALITY_FLAC {
            "flac"
        } else {
            "mp3"
        };
        let reader = DeezerAudioReader {
            playback,
            source,
            total,
            track_key,
            consumed: 0,
            reported: false,
        };
        Ok(AudioSource::new(
            Some(total),
            true,
            Some(codec.to_owned()),
            reader,
        ))
    }

    async fn lyrics(
        &self,
        _track_id: &TrackId,
        _cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::unsupported())
    }
}

fn choose_quality(
    entitlement: DeezerEntitlement,
    requested: Option<&str>,
) -> Result<&'static str, ProviderError> {
    match requested {
        Some(quality) if entitlement.is_entitled(quality) => match quality {
            QUALITY_MP3_128 => Ok(QUALITY_MP3_128),
            QUALITY_MP3_320 => Ok(QUALITY_MP3_320),
            QUALITY_FLAC => Ok(QUALITY_FLAC),
            _ => Err(DeezerError::InvalidIdentifier { entity: "quality" }.into_invalid()),
        },
        Some(_) => Err(DeezerError::QualityNotEntitled.into_unavailable()),
        None => entitlement
            .highest_quality()
            .ok_or_else(ProviderError::unsupported),
    }
}

struct DeezerAudioReader {
    playback: Arc<MediaPlayback>,
    source: Zeroizing<String>,
    total: u64,
    track_key: SecretBytes,
    consumed: u64,
    reported: bool,
}

#[async_trait]
impl AudioReader for DeezerAudioReader {
    async fn read_range(
        &mut self,
        start: u64,
        length: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        if length == 0 || start >= self.total {
            return Ok(Vec::new());
        }
        let end_exclusive = start.saturating_add(length as u64).min(self.total);
        let mut remaining = usize::try_from(end_exclusive - start).map_err(|_| {
            DeezerError::StreamCorrupt {
                detail: "requested range is too large",
            }
            .into_invalid()
        })?;
        let (mut fetch_start, _, mut drop_prefix) = crate::crypto::block_align(start);
        let mut output = Vec::with_capacity(remaining);
        while remaining > 0 {
            let needed_end = fetch_start
                .saturating_add(drop_prefix as u64)
                .saturating_add(remaining as u64)
                .min(self.total);
            let block = BLOCK_SIZE as u64;
            let block_end = needed_end.div_ceil(block).saturating_mul(block);
            let chunk_end = block_end
                .min(fetch_start.saturating_add(MAX_CHUNK_BYTES as u64))
                .min(self.total);
            if chunk_end <= fetch_start {
                return Err(DeezerError::StreamCorrupt {
                    detail: "reader range made no progress",
                }
                .into_invalid());
            }
            let fetch = self
                .playback
                .fetch_range(&mut self.source, fetch_start, chunk_end - 1, cancel)
                .await?;
            if fetch.total != self.total {
                return Err(DeezerError::StreamCorrupt {
                    detail: "stream length changed between reads",
                }
                .into_invalid());
            }
            let plain = Zeroizing::new(decrypt_striped(
                &fetch.bytes,
                fetch_start / block,
                drop_prefix,
                &self.track_key,
            )?);
            let wanted = remaining.min(plain.len());
            if wanted == 0 {
                return Err(DeezerError::StreamCorrupt {
                    detail: "decrypted range was empty",
                }
                .into_invalid());
            }
            output.extend_from_slice(&plain[..wanted]);
            remaining -= wanted;
            fetch_start = chunk_end;
            drop_prefix = 0;
            self.consumed = self.consumed.saturating_add(wanted as u64);
            if !self.reported && self.consumed >= LISTEN_REPORT_THRESHOLD_BYTES {
                self.reported = true;
                self.playback.spawn_listen_report();
            }
        }
        Ok(output)
    }
}
