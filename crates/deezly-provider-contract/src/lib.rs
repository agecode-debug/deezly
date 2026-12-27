//! Shared provider contract test suite for Deezly (REQ-201, REQ-202, ADR 0006).
//!
//! Every provider implementation runs [`run_contract`] and
//! [`run_fault_contract`] from its own tests with provider-specific fixtures.
//! The functions return [`ContractError`] instead of asserting or panicking.
//! The suite performs no network access and uses no real credential.
//! Supported writable groups (playlists, favourites) are exercised with
//! create, update and cleanup calls, so run the suite on a fresh provider
//! instance.

use std::collections::HashSet;
use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use deezly_domain::capability::{Capabilities, Support};
use deezly_domain::error::{ProviderError, ProviderErrorKind};
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::{AuthKind, SearchItem, Track};
use deezly_domain::page::Cursor;
use deezly_domain::provider::MusicProvider;
use tokio_util::sync::CancellationToken;

/// Query text expected to return no results from every provider.
pub const EMPTY_QUERY: &str = "deezly-contract-empty-query-zzz";

/// Maximum number of pages walked before a pagination check fails.
pub const MAX_PAGES: usize = 100;

const CHECK_CAPABILITY: &str = "capability consistency";
const CHECK_CATALOGUE: &str = "catalogue metadata";
const CHECK_SEARCH: &str = "search and pagination";
const CHECK_PAGINATION: &str = "pagination";
const CHECK_CANCELLATION: &str = "cancellation";
const CHECK_STREAM: &str = "stream contract";
const CHECK_ACCOUNT: &str = "account groups";
const CHECK_MALFORMED: &str = "malformed input";
const CHECK_FAULTS: &str = "fault mapping";

/// Provider-specific identifiers and inputs for the contract suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractFixtures {
    /// Query text that yields at least one search result.
    pub search_query: String,
    /// Existing track identifier.
    pub track_id: TrackId,
    /// Existing album identifier.
    pub album_id: AlbumId,
    /// Existing artist identifier.
    pub artist_id: ArtistId,
    /// Existing playlist identifier when playlists are supported.
    pub playlist_id: PlaylistId,
    /// Declared quality identifier when audio quality is supported.
    pub quality_id: String,
}

/// Fault scenarios injected by the fault contract through a provider factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultSpec {
    /// Transport timeout.
    Timeout,
    /// Rate limit with a provider delay.
    RateLimit {
        /// Delay requested by the provider.
        retry_after: Duration,
    },
    /// Invalid, expired, or revoked session.
    AuthExpired,
    /// Malformed or undecodable response.
    InvalidContent,
    /// Failure while resolving or reading the audio stream.
    StreamFailure,
}

/// Failure returned by a contract check.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("contract check `{check}` failed: {detail}")]
pub struct ContractError {
    /// Name of the contract check family.
    pub check: &'static str,
    /// What failed.
    pub detail: String,
}

impl ContractError {
    /// Creates a contract failure.
    pub fn new(check: &'static str, detail: impl Into<String>) -> Self {
        Self {
            check,
            detail: detail.into(),
        }
    }
}

/// Runs the full provider contract suite against `provider`.
///
/// Checks capability consistency, unsupported-method behaviour, catalogue
/// metadata, search pagination, cancellation, the stream contract, account
/// groups (playlists, favourites), malformed inputs, and that supported
/// methods succeed with the provided fixtures.
pub async fn run_contract(
    provider: &dyn MusicProvider,
    fixtures: &ContractFixtures,
) -> Result<(), ContractError> {
    let cancel = CancellationToken::new();
    let capabilities = provider.capabilities();
    check_capability_consistency(provider, &capabilities, fixtures)?;
    check_unsupported_methods(provider, &capabilities, fixtures, &cancel).await?;
    check_catalogue(provider, &capabilities, fixtures, &cancel).await?;
    check_search(provider, &capabilities, fixtures, &cancel).await?;
    check_cancellation(provider, &capabilities, fixtures).await?;
    check_stream(provider, &capabilities, fixtures, &cancel).await?;
    check_account_groups(provider, &capabilities, fixtures, &cancel).await?;
    check_malformed_inputs(provider, &capabilities, &cancel).await?;
    Ok(())
}

/// Runs the fault-injection contract using providers built by `make_provider`.
///
/// The factory must return a fresh provider for each [`FaultSpec`]. Each fault
/// provider must support search and full playback; search carries timeout,
/// rate-limit, authentication, and invalid-content faults, and audio
/// resolution carries the stream failure fault.
pub async fn run_fault_contract<F>(
    make_provider: F,
    fixtures: &ContractFixtures,
) -> Result<(), ContractError>
where
    F: Fn(FaultSpec) -> Box<dyn MusicProvider>,
{
    let cancel = CancellationToken::new();

    let timeout_provider = make_provider(FaultSpec::Timeout);
    let timeout_error = search_fault_error(timeout_provider.as_ref(), fixtures, &cancel).await?;
    expect_error_kind(
        &timeout_error,
        CHECK_FAULTS,
        "timeout",
        ProviderErrorKind::Network,
    )?;
    require_source(&timeout_error, CHECK_FAULTS, "timeout error")?;

    let retry_after = Duration::from_secs(17);
    let rate_provider = make_provider(FaultSpec::RateLimit { retry_after });
    let rate_error = search_fault_error(rate_provider.as_ref(), fixtures, &cancel).await?;
    expect_error_kind(
        &rate_error,
        CHECK_FAULTS,
        "rate limit",
        ProviderErrorKind::RateLimited,
    )?;
    ensure(
        rate_error.retry_after() == Some(retry_after),
        CHECK_FAULTS,
        format!(
            "rate limit retry_after is {:?}, expected {retry_after:?}",
            rate_error.retry_after()
        ),
    )?;
    require_source(&rate_error, CHECK_FAULTS, "rate limit error")?;

    let auth_provider = make_provider(FaultSpec::AuthExpired);
    let auth_error = search_fault_error(auth_provider.as_ref(), fixtures, &cancel).await?;
    expect_error_kind(
        &auth_error,
        CHECK_FAULTS,
        "auth expired",
        ProviderErrorKind::AuthExpired,
    )?;
    require_source(&auth_error, CHECK_FAULTS, "auth expired error")?;

    let invalid_provider = make_provider(FaultSpec::InvalidContent);
    let invalid_error = search_fault_error(invalid_provider.as_ref(), fixtures, &cancel).await?;
    expect_error_kind(
        &invalid_error,
        CHECK_FAULTS,
        "invalid content",
        ProviderErrorKind::InvalidContent,
    )?;
    require_source(&invalid_error, CHECK_FAULTS, "invalid content error")?;

    let stream_provider = make_provider(FaultSpec::StreamFailure);
    let capabilities = stream_provider.capabilities();
    ensure(
        capabilities.full_playback.is_supported(),
        CHECK_FAULTS,
        "fault contract requires full playback",
    )?;
    let quality = if capabilities.audio_quality.is_supported() {
        Some(fixtures.quality_id.as_str())
    } else {
        None
    };
    let Err(stream_error) = stream_provider
        .resolve_audio(&fixtures.track_id, quality, &cancel)
        .await
    else {
        return Err(ContractError::new(
            CHECK_FAULTS,
            "stream failure fault returned Ok from resolve_audio",
        ));
    };
    expect_error_kind(
        &stream_error,
        CHECK_FAULTS,
        "stream failure",
        ProviderErrorKind::InvalidContent,
    )?;
    require_source(&stream_error, CHECK_FAULTS, "stream failure error")?;
    Ok(())
}

fn check_capability_consistency(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
) -> Result<(), ContractError> {
    ensure(
        !provider.id().trim().is_empty(),
        CHECK_CAPABILITY,
        "provider id must not be empty",
    )?;

    let mut quality_ids = HashSet::new();
    for quality in &capabilities.qualities {
        ensure(
            !quality.id.trim().is_empty() && !quality.label_key.trim().is_empty(),
            CHECK_CAPABILITY,
            "declared qualities need non-empty id and label key",
        )?;
        ensure(
            !quality.codec.trim().is_empty(),
            CHECK_CAPABILITY,
            "declared qualities need a non-empty codec",
        )?;
        ensure(
            quality_ids.insert(quality.id.as_str()),
            CHECK_CAPABILITY,
            format!("duplicate declared quality id {}", quality.id),
        )?;
    }
    match capabilities.audio_quality {
        Support::Supported => {
            ensure(
                !capabilities.qualities.is_empty(),
                CHECK_CAPABILITY,
                "audio quality declared supported but no quality is listed",
            )?;
            ensure(
                quality_ids.contains(fixtures.quality_id.as_str()),
                CHECK_CAPABILITY,
                format!("fixture quality {} is not declared", fixtures.quality_id),
            )?;
        }
        Support::Unsupported => {
            ensure(
                capabilities.qualities.is_empty(),
                CHECK_CAPABILITY,
                "audio quality declared unsupported but qualities are listed",
            )?;
        }
        Support::Conditional(_) => {}
    }

    match capabilities.rate_budget {
        Support::Supported => {
            let limit = capabilities.rate_budget_limit.ok_or_else(|| {
                ContractError::new(
                    CHECK_CAPABILITY,
                    "rate budget declared supported without a limit",
                )
            })?;
            ensure(
                provider.rate_budget() == Some(limit),
                CHECK_CAPABILITY,
                "rate_budget() does not match rate_budget_limit",
            )?;
        }
        Support::Unsupported => {
            ensure(
                capabilities.rate_budget_limit.is_none(),
                CHECK_CAPABILITY,
                "rate budget declared unsupported with a limit",
            )?;
            ensure(
                provider.rate_budget().is_none(),
                CHECK_CAPABILITY,
                "rate_budget() must be None when rate budget is unsupported",
            )?;
        }
        Support::Conditional(_) => {}
    }

    match capabilities.authentication {
        Support::Supported => ensure(
            capabilities.auth_kind != AuthKind::None,
            CHECK_CAPABILITY,
            "authentication declared supported with AuthKind::None",
        )?,
        Support::Unsupported => ensure(
            capabilities.auth_kind == AuthKind::None,
            CHECK_CAPABILITY,
            "authentication declared unsupported with an auth kind",
        )?,
        Support::Conditional(_) => {}
    }
    Ok(())
}

async fn check_unsupported_methods(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    if capabilities.catalogue.is_unsupported() {
        expect_unsupported(provider.artist(&fixtures.artist_id, cancel).await, "artist")?;
        expect_unsupported(provider.album(&fixtures.album_id, cancel).await, "album")?;
        expect_unsupported(provider.track(&fixtures.track_id, cancel).await, "track")?;
    }
    if capabilities.search.is_unsupported() {
        expect_unsupported(
            provider.search(&fixtures.search_query, None, cancel).await,
            "search",
        )?;
    }
    if capabilities.full_playback.is_unsupported() {
        expect_unsupported(
            provider
                .resolve_audio(&fixtures.track_id, None, cancel)
                .await,
            "resolve_audio",
        )?;
    }
    if capabilities.playlists.is_unsupported() {
        expect_unsupported(
            provider.playlist(&fixtures.playlist_id, cancel).await,
            "playlist",
        )?;
        expect_unsupported(
            provider
                .playlist_tracks(&fixtures.playlist_id, None, cancel)
                .await,
            "playlist_tracks",
        )?;
        expect_unsupported(
            provider.account_playlists(None, cancel).await,
            "account_playlists",
        )?;
        expect_unsupported(
            provider.playlist_create("Contract", cancel).await,
            "playlist_create",
        )?;
        expect_unsupported(
            provider
                .playlist_update(&fixtures.playlist_id, "Contract", cancel)
                .await,
            "playlist_update",
        )?;
        expect_unsupported(
            provider
                .playlist_delete(&fixtures.playlist_id, cancel)
                .await,
            "playlist_delete",
        )?;
    }
    if capabilities.favourites.is_unsupported() {
        expect_unsupported(provider.favourites(None, cancel).await, "favourites")?;
        expect_unsupported(
            provider
                .set_favourite(&fixtures.track_id, true, cancel)
                .await,
            "set_favourite",
        )?;
    }
    if capabilities.lyrics.is_unsupported() {
        expect_unsupported(provider.lyrics(&fixtures.track_id, cancel).await, "lyrics")?;
    }
    if capabilities.authentication.is_unsupported() {
        expect_unsupported(provider.authenticate("", cancel).await, "authenticate")?;
        expect_unsupported(provider.account(cancel).await, "account")?;
    }
    Ok(())
}

async fn check_catalogue(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    if !capabilities.catalogue.is_supported() {
        return Ok(());
    }
    let artist = expect_ok(
        provider.artist(&fixtures.artist_id, cancel).await,
        CHECK_CATALOGUE,
        "artist",
    )?;
    ensure(
        artist.id == fixtures.artist_id,
        CHECK_CATALOGUE,
        "artist identifier mismatch",
    )?;
    let album = expect_ok(
        provider.album(&fixtures.album_id, cancel).await,
        CHECK_CATALOGUE,
        "album",
    )?;
    ensure(
        album.id == fixtures.album_id,
        CHECK_CATALOGUE,
        "album identifier mismatch",
    )?;
    let track = expect_ok(
        provider.track(&fixtures.track_id, cancel).await,
        CHECK_CATALOGUE,
        "track",
    )?;
    ensure(
        track.id == fixtures.track_id,
        CHECK_CATALOGUE,
        "track identifier mismatch",
    )?;
    if capabilities.playlists.is_supported() {
        let playlist = expect_ok(
            provider.playlist(&fixtures.playlist_id, cancel).await,
            CHECK_CATALOGUE,
            "playlist",
        )?;
        ensure(
            playlist.id == fixtures.playlist_id,
            CHECK_CATALOGUE,
            "playlist identifier mismatch",
        )?;
        let tracks = walk_playlist_tracks(provider, &fixtures.playlist_id, cancel).await?;
        let mut seen = HashSet::new();
        for entry in &tracks {
            ensure(
                seen.insert(entry.id.as_str().to_owned()),
                CHECK_CATALOGUE,
                format!("playlist track {} returned twice", entry.id),
            )?;
        }
    }
    Ok(())
}

async fn check_search(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    if !capabilities.search.is_supported() {
        return Ok(());
    }
    let items = walk_search(provider, &fixtures.search_query, cancel).await?;
    ensure(
        !items.is_empty(),
        CHECK_SEARCH,
        "fixture search query returned no result",
    )?;
    let mut seen = HashSet::new();
    for item in &items {
        ensure(
            seen.insert(item.key()),
            CHECK_SEARCH,
            "search returned the same item more than once",
        )?;
    }

    let empty_page = expect_ok(
        provider.search(EMPTY_QUERY, None, cancel).await,
        CHECK_SEARCH,
        "empty query",
    )?;
    ensure(
        empty_page.items.is_empty(),
        CHECK_SEARCH,
        "empty query sentinel must return no items",
    )?;
    ensure(
        empty_page.next.is_none(),
        CHECK_SEARCH,
        "empty query sentinel must not return a next cursor",
    )?;

    let foreign = provider
        .search(
            &fixtures.search_query,
            Some(Cursor::new("deezly-foreign-cursor")),
            cancel,
        )
        .await;
    expect_kind_in(
        foreign,
        CHECK_SEARCH,
        "foreign cursor",
        &[
            ProviderErrorKind::Unsupported,
            ProviderErrorKind::InvalidContent,
        ],
    )?;
    Ok(())
}

async fn check_cancellation(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
) -> Result<(), ContractError> {
    let cancelled = CancellationToken::new();
    cancelled.cancel();

    let Err(search_error) = provider
        .search(&fixtures.search_query, None, &cancelled)
        .await
    else {
        return Err(ContractError::new(
            CHECK_CANCELLATION,
            "cancelled search returned Ok",
        ));
    };
    expect_error_kind(
        &search_error,
        CHECK_CANCELLATION,
        "cancelled search",
        ProviderErrorKind::Unavailable,
    )?;
    ensure(
        search_error.to_string().to_lowercase().contains("cancel"),
        CHECK_CANCELLATION,
        "cancelled search error must mention cancellation",
    )?;
    require_source(&search_error, CHECK_CANCELLATION, "cancelled search error")?;

    if capabilities.catalogue.is_supported() {
        let Err(error) = provider.track(&fixtures.track_id, &cancelled).await else {
            return Err(ContractError::new(
                CHECK_CANCELLATION,
                "cancelled track lookup returned Ok",
            ));
        };
        expect_error_kind(
            &error,
            CHECK_CANCELLATION,
            "cancelled track lookup",
            ProviderErrorKind::Unavailable,
        )?;
    }
    if capabilities.full_playback.is_supported() {
        let Err(error) = provider
            .resolve_audio(&fixtures.track_id, None, &cancelled)
            .await
        else {
            return Err(ContractError::new(
                CHECK_CANCELLATION,
                "cancelled resolve_audio returned Ok",
            ));
        };
        expect_error_kind(
            &error,
            CHECK_CANCELLATION,
            "cancelled resolve_audio",
            ProviderErrorKind::Unavailable,
        )?;
    }

    let active = CancellationToken::new();
    {
        let unpolled = provider.search(&fixtures.search_query, None, &active);
        drop(unpolled);
    }
    {
        let mut polled = std::pin::pin!(provider.search(&fixtures.search_query, None, &active));
        let mut context = Context::from_waker(Waker::noop());
        match polled.as_mut().poll(&mut context) {
            Poll::Ready(result) => {
                let _ = expect_ok(result, CHECK_CANCELLATION, "polled search")?;
            }
            Poll::Pending => {}
        }
    }
    let page = expect_ok(
        provider.search(&fixtures.search_query, None, &active).await,
        CHECK_CANCELLATION,
        "search after a dropped future",
    )?;
    ensure(
        page.next.is_some() || !page.items.is_empty(),
        CHECK_CANCELLATION,
        "provider returned no data after a dropped future",
    )?;
    Ok(())
}

async fn check_stream(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    if !capabilities.full_playback.is_supported() {
        return Ok(());
    }
    let quality = if capabilities.audio_quality.is_supported() {
        Some(fixtures.quality_id.as_str())
    } else {
        None
    };
    let mut source = expect_ok(
        provider
            .resolve_audio(&fixtures.track_id, quality, cancel)
            .await,
        CHECK_STREAM,
        "resolve_audio",
    )?;
    let length = source.length();
    let seekable = source.seekable();
    let first = expect_ok(
        source.read_range(0, 8, cancel).await,
        CHECK_STREAM,
        "read at offset 0",
    )?;
    ensure(
        !first.is_empty(),
        CHECK_STREAM,
        "read at offset 0 returned no bytes",
    )?;
    ensure(
        first.len() <= 8,
        CHECK_STREAM,
        "read_range returned more bytes than requested",
    )?;
    if let Some(total) = length {
        ensure(
            total > 0,
            CHECK_STREAM,
            "declared stream length must be positive",
        )?;
        let expected = usize::try_from(total.min(8)).unwrap_or(usize::MAX);
        ensure(
            first.len() == expected,
            CHECK_STREAM,
            format!(
                "read at offset 0 returned {} bytes, expected {expected}",
                first.len()
            ),
        )?;
        let at_end = expect_ok(
            source.read_range(total, 8, cancel).await,
            CHECK_STREAM,
            "read at stream end",
        )?;
        ensure(
            at_end.is_empty(),
            CHECK_STREAM,
            "read at the declared end must return no bytes",
        )?;
        let past_end = expect_ok(
            source.read_range(total.saturating_add(16), 8, cancel).await,
            CHECK_STREAM,
            "read past stream end",
        )?;
        ensure(
            past_end.is_empty(),
            CHECK_STREAM,
            "read past the declared end must return no bytes",
        )?;
    }
    if seekable {
        check_seekable_reads(&mut source, length, &first, cancel).await?;
    } else {
        expect_kind_in(
            source.read_range(1, 4, cancel).await,
            CHECK_STREAM,
            "non-seekable offset read",
            &[ProviderErrorKind::Unsupported],
        )?;
    }

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    expect_kind_in(
        source.read_range(0, 4, &cancelled).await,
        CHECK_STREAM,
        "cancelled read",
        &[ProviderErrorKind::Unavailable],
    )?;
    Ok(())
}

async fn check_seekable_reads(
    source: &mut deezly_domain::provider::AudioSource,
    length: Option<u64>,
    first: &[u8],
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    let slice = expect_ok(
        source.read_range(1, 4, cancel).await,
        CHECK_STREAM,
        "seeked read at offset 1",
    )?;
    ensure(
        slice.len() <= 4,
        CHECK_STREAM,
        "seeked read returned more bytes than requested",
    )?;
    let Some(total) = length else {
        return Ok(());
    };
    if total <= 1_048_576 {
        let total_usize = usize::try_from(total).unwrap_or(usize::MAX);
        let full = expect_ok(
            source.read_range(0, total_usize, cancel).await,
            CHECK_STREAM,
            "full stream read",
        )?;
        ensure(
            full.len() == total_usize,
            CHECK_STREAM,
            format!(
                "full stream read returned {} bytes, expected {total_usize}",
                full.len()
            ),
        )?;
        ensure(
            full.get(..first.len()) == Some(first),
            CHECK_STREAM,
            "repeated reads return different bytes",
        )?;
        let start = 1_usize.min(total_usize);
        let end = (start + 4).min(total_usize);
        ensure(
            slice.as_slice() == &full[start..end],
            CHECK_STREAM,
            "seeked read does not match the full stream slice",
        )?;
        if total_usize >= 2 {
            let tail_start = total_usize - 2;
            let tail = expect_ok(
                source.read_range(total - 2, 8, cancel).await,
                CHECK_STREAM,
                "tail read",
            )?;
            ensure(
                tail.as_slice() == &full[tail_start..],
                CHECK_STREAM,
                "tail read does not stop at end of stream",
            )?;
        }
    } else if total > 1 {
        let expected = usize::try_from((total - 1).min(4)).unwrap_or(usize::MAX);
        ensure(
            slice.len() == expected,
            CHECK_STREAM,
            format!(
                "seeked read returned {} bytes, expected {expected}",
                slice.len()
            ),
        )?;
    }
    Ok(())
}

async fn check_account_groups(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    if capabilities.playlists.is_supported() {
        let playlists = walk_account_playlists(provider, cancel).await?;
        let mut seen = HashSet::new();
        for playlist in &playlists {
            ensure(
                seen.insert(playlist.id.as_str().to_owned()),
                CHECK_ACCOUNT,
                format!("account playlist {} returned twice", playlist.id),
            )?;
        }
        let created = expect_ok(
            provider
                .playlist_create("Contract test playlist", cancel)
                .await,
            CHECK_ACCOUNT,
            "playlist_create",
        )?;
        ensure(
            created.title == "Contract test playlist",
            CHECK_ACCOUNT,
            "created playlist title mismatch",
        )?;
        let updated = expect_ok(
            provider
                .playlist_update(&created.id, "Contract test renamed", cancel)
                .await,
            CHECK_ACCOUNT,
            "playlist_update",
        )?;
        ensure(
            updated.id == created.id && updated.title == "Contract test renamed",
            CHECK_ACCOUNT,
            "updated playlist mismatch",
        )?;
        expect_ok(
            provider.playlist_delete(&created.id, cancel).await,
            CHECK_ACCOUNT,
            "playlist_delete",
        )?;
        let after = walk_account_playlists(provider, cancel).await?;
        ensure(
            !after.iter().any(|playlist| playlist.id == created.id),
            CHECK_ACCOUNT,
            "deleted playlist is still listed",
        )?;
    }
    if capabilities.favourites.is_supported() {
        let _ = walk_favourites(provider, cancel).await?;
        expect_ok(
            provider
                .set_favourite(&fixtures.track_id, true, cancel)
                .await,
            CHECK_ACCOUNT,
            "set_favourite(true)",
        )?;
        let with_track = walk_favourites(provider, cancel).await?;
        ensure(
            with_track.iter().any(|track| track.id == fixtures.track_id),
            CHECK_ACCOUNT,
            "favourite track is missing after set_favourite(true)",
        )?;
        expect_ok(
            provider
                .set_favourite(&fixtures.track_id, false, cancel)
                .await,
            CHECK_ACCOUNT,
            "set_favourite(false)",
        )?;
        let without = walk_favourites(provider, cancel).await?;
        ensure(
            !without.iter().any(|track| track.id == fixtures.track_id),
            CHECK_ACCOUNT,
            "favourite track is still listed after set_favourite(false)",
        )?;
    }
    Ok(())
}

async fn check_malformed_inputs(
    provider: &dyn MusicProvider,
    capabilities: &Capabilities,
    cancel: &CancellationToken,
) -> Result<(), ContractError> {
    let _ = provider.artist(&ArtistId::new(""), cancel).await;
    let _ = provider.album(&AlbumId::new("\0"), cancel).await;
    let _ = provider
        .track(&TrackId::new("bad id with spaces"), cancel)
        .await;
    let _ = provider.playlist(&PlaylistId::new(""), cancel).await;
    let _ = provider.search("", None, cancel).await;
    let _ = provider.search("   ", None, cancel).await;

    if capabilities.catalogue.is_supported() {
        let result = provider.track(&TrackId::new(""), cancel).await;
        match result {
            Ok(_) => {
                return Err(ContractError::new(
                    CHECK_MALFORMED,
                    "track lookup accepted an empty identifier",
                ));
            }
            Err(error) => ensure(
                error.kind() != ProviderErrorKind::Unsupported,
                CHECK_MALFORMED,
                format!("track lookup on a malformed id returned {:?}", error.kind()),
            )?,
        }
    }
    if capabilities.full_playback.is_supported() {
        let result = provider
            .resolve_audio(&TrackId::new(""), None, cancel)
            .await;
        match result {
            Ok(_) => {
                return Err(ContractError::new(
                    CHECK_MALFORMED,
                    "resolve_audio accepted an empty track identifier",
                ));
            }
            Err(error) => ensure(
                error.kind() != ProviderErrorKind::Unsupported,
                CHECK_MALFORMED,
                format!(
                    "resolve_audio on a malformed id returned {:?}",
                    error.kind()
                ),
            )?,
        }
    }
    Ok(())
}

async fn walk_search(
    provider: &dyn MusicProvider,
    query: &str,
    cancel: &CancellationToken,
) -> Result<Vec<SearchItem>, ContractError> {
    let mut items = Vec::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors = HashSet::new();
    for _ in 0..MAX_PAGES {
        let page = expect_ok(
            provider.search(query, cursor.clone(), cancel).await,
            CHECK_SEARCH,
            "search page",
        )?;
        items.extend(page.items);
        let Some(next) = page.next else {
            return Ok(items);
        };
        if cursor.as_ref() == Some(&next) || !seen_cursors.insert(next.as_str().to_owned()) {
            return Err(ContractError::new(
                CHECK_SEARCH,
                "search cursor repeated before the end of the walk",
            ));
        }
        cursor = Some(next);
    }
    Err(ContractError::new(
        CHECK_SEARCH,
        format!("search walk exceeded {MAX_PAGES} pages"),
    ))
}

async fn walk_playlist_tracks(
    provider: &dyn MusicProvider,
    playlist_id: &PlaylistId,
    cancel: &CancellationToken,
) -> Result<Vec<Track>, ContractError> {
    let mut tracks = Vec::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors = HashSet::new();
    for _ in 0..MAX_PAGES {
        let page = expect_ok(
            provider
                .playlist_tracks(playlist_id, cursor.clone(), cancel)
                .await,
            CHECK_PAGINATION,
            "playlist track page",
        )?;
        tracks.extend(page.items);
        let Some(next) = page.next else {
            return Ok(tracks);
        };
        if cursor.as_ref() == Some(&next) || !seen_cursors.insert(next.as_str().to_owned()) {
            return Err(ContractError::new(
                CHECK_PAGINATION,
                "playlist track cursor repeated before the end of the walk",
            ));
        }
        cursor = Some(next);
    }
    Err(ContractError::new(
        CHECK_PAGINATION,
        format!("playlist track walk exceeded {MAX_PAGES} pages"),
    ))
}

async fn walk_account_playlists(
    provider: &dyn MusicProvider,
    cancel: &CancellationToken,
) -> Result<Vec<deezly_domain::model::Playlist>, ContractError> {
    let mut playlists = Vec::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors = HashSet::new();
    for _ in 0..MAX_PAGES {
        let page = expect_ok(
            provider.account_playlists(cursor.clone(), cancel).await,
            CHECK_PAGINATION,
            "account playlist page",
        )?;
        playlists.extend(page.items);
        let Some(next) = page.next else {
            return Ok(playlists);
        };
        if cursor.as_ref() == Some(&next) || !seen_cursors.insert(next.as_str().to_owned()) {
            return Err(ContractError::new(
                CHECK_PAGINATION,
                "account playlist cursor repeated before the end of the walk",
            ));
        }
        cursor = Some(next);
    }
    Err(ContractError::new(
        CHECK_PAGINATION,
        format!("account playlist walk exceeded {MAX_PAGES} pages"),
    ))
}

async fn walk_favourites(
    provider: &dyn MusicProvider,
    cancel: &CancellationToken,
) -> Result<Vec<Track>, ContractError> {
    let mut tracks = Vec::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors = HashSet::new();
    for _ in 0..MAX_PAGES {
        let page = expect_ok(
            provider.favourites(cursor.clone(), cancel).await,
            CHECK_PAGINATION,
            "favourites page",
        )?;
        tracks.extend(page.items);
        let Some(next) = page.next else {
            return Ok(tracks);
        };
        if cursor.as_ref() == Some(&next) || !seen_cursors.insert(next.as_str().to_owned()) {
            return Err(ContractError::new(
                CHECK_PAGINATION,
                "favourites cursor repeated before the end of the walk",
            ));
        }
        cursor = Some(next);
    }
    Err(ContractError::new(
        CHECK_PAGINATION,
        format!("favourites walk exceeded {MAX_PAGES} pages"),
    ))
}

async fn search_fault_error(
    provider: &dyn MusicProvider,
    fixtures: &ContractFixtures,
    cancel: &CancellationToken,
) -> Result<ProviderError, ContractError> {
    let capabilities = provider.capabilities();
    ensure(
        capabilities.search.is_supported(),
        CHECK_FAULTS,
        "fault contract requires search",
    )?;
    match provider.search(&fixtures.search_query, None, cancel).await {
        Ok(_) => Err(ContractError::new(
            CHECK_FAULTS,
            "fault provider returned Ok from search",
        )),
        Err(error) => Ok(error),
    }
}

fn ensure(
    condition: bool,
    check: &'static str,
    detail: impl Into<String>,
) -> Result<(), ContractError> {
    if condition {
        Ok(())
    } else {
        Err(ContractError::new(check, detail))
    }
}

fn expect_ok<T>(
    result: Result<T, ProviderError>,
    check: &'static str,
    context: &str,
) -> Result<T, ContractError> {
    result.map_err(|error| {
        ContractError::new(
            check,
            format!(
                "{context}: expected success, got {:?}: {error}",
                error.kind()
            ),
        )
    })
}

fn expect_unsupported<T>(
    result: Result<T, ProviderError>,
    context: &str,
) -> Result<(), ContractError> {
    expect_kind_in(
        result,
        CHECK_CAPABILITY,
        context,
        &[ProviderErrorKind::Unsupported],
    )
}

fn expect_kind_in<T>(
    result: Result<T, ProviderError>,
    check: &'static str,
    context: &str,
    expected: &[ProviderErrorKind],
) -> Result<(), ContractError> {
    match result {
        Ok(_) => Err(ContractError::new(
            check,
            format!("{context}: expected error {expected:?}, got Ok"),
        )),
        Err(error) => {
            if expected.contains(&error.kind()) {
                Ok(())
            } else {
                Err(ContractError::new(
                    check,
                    format!(
                        "{context}: expected error {expected:?}, got {:?} ({error})",
                        error.kind()
                    ),
                ))
            }
        }
    }
}

fn expect_error_kind(
    error: &ProviderError,
    check: &'static str,
    context: &str,
    expected: ProviderErrorKind,
) -> Result<(), ContractError> {
    ensure(
        error.kind() == expected,
        check,
        format!(
            "{context}: expected error kind {expected:?}, got {:?}",
            error.kind()
        ),
    )
}

fn require_source(
    error: &ProviderError,
    check: &'static str,
    context: &str,
) -> Result<(), ContractError> {
    ensure(
        std::error::Error::source(error).is_some(),
        check,
        format!("{context}: error source chain is empty"),
    )
}
