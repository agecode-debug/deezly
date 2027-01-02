//! Metadata cache read-through service (ADR 0008, M4-R2).
//!
//! Only public catalogue entities (artist, album, track, public playlist) pass
//! through this service. Search result pages and account-scoped entities
//! (account playlists, favourites, local playlists) never use it, which the
//! store enforces with [`CacheEntityKind`]. Entries younger than the TTL are
//! served without a network call; stale entries are refreshed once and shown
//! with a stale marker when the refresh fails. Expired rows are cleaned at
//! startup at most once per day. The service holds no second in-memory copy:
//! the store is the single cache, so purges always clear every cached row.

use std::fmt;
use std::future::Future;
use std::sync::Arc;

use deezly_domain::error::{ProviderError, ProviderErrorKind};
use deezly_domain::store::{
    CacheEntityKind, CacheEntry, CacheFreshness, CachePolicy, CachePurgeResult, CacheStats,
    MetadataCache, SettingsStore, StoreError,
};

use crate::clock::Clock;

/// Reserved settings key storing the last expired-cleanup timestamp.
pub const CACHE_LAST_CLEANUP_KEY: &str = "cache_last_cleanup_at";
const DAY_SECONDS: i64 = 24 * 60 * 60;

/// Outcome of a read-through metadata lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheRead {
    /// JSON payload served to the caller.
    pub payload_json: String,
    /// Freshness marker: fresh data or stale data shown after a failed refresh.
    pub freshness: CacheFreshness,
    /// Normalised provider error kind when a stale refresh failed.
    pub refresh_error: Option<ProviderErrorKind>,
}

/// Read-through metadata cache with daily cleanup and purge operations.
pub struct MetadataCacheService {
    cache: Arc<dyn MetadataCache>,
    settings: Arc<dyn SettingsStore>,
    policy: CachePolicy,
    clock: Arc<dyn Clock>,
}

impl fmt::Debug for MetadataCacheService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MetadataCacheService")
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl MetadataCacheService {
    /// Creates the cache service over the cache, settings, policy, and clock.
    #[must_use]
    pub fn new(
        cache: Arc<dyn MetadataCache>,
        settings: Arc<dyn SettingsStore>,
        policy: CachePolicy,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            cache,
            settings,
            policy,
            clock,
        }
    }

    /// Returns the policy used to classify entries.
    #[must_use]
    pub const fn policy(&self) -> CachePolicy {
        self.policy
    }

    /// Returns fresh cached metadata, or fetches it once through `fetch`.
    ///
    /// * Fresh entry: returned without calling `fetch`.
    /// * Stale entry: `fetch` is called; on success the entry is refreshed and
    ///   returned fresh, on failure the stale payload is returned with
    ///   [`CacheFreshness::Stale`] and the provider error kind.
    /// * Miss or expired entry: `fetch` is called; its error is returned when
    ///   the fetch fails.
    ///
    /// Cache backend and write failures are logged and never fail the lookup.
    /// Writes rejected by the size policy (`Ok(false)`) are ignored.
    pub async fn read_through<F, Fut>(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
        fetch: F,
    ) -> Result<CacheRead, ProviderError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<String, ProviderError>>,
    {
        let now = self.clock.now_unix_seconds();
        let cached = match self
            .cache
            .get_metadata(provider_id, kind, entity_id, now)
            .await
        {
            Ok(entry) => entry,
            Err(error) => {
                tracing::warn!(%error, "metadata cache read failed; treating as a miss");
                None
            }
        };
        if let Some(entry) = cached {
            match entry.freshness(&self.policy, now) {
                CacheFreshness::Fresh => {
                    return Ok(CacheRead {
                        payload_json: entry.payload_json,
                        freshness: CacheFreshness::Fresh,
                        refresh_error: None,
                    });
                }
                CacheFreshness::Stale => {
                    return self
                        .refresh_stale(provider_id, kind, entity_id, entry.payload_json, now, fetch)
                        .await;
                }
                CacheFreshness::Expired => {}
            }
        }
        let payload_json = fetch().await?;
        self.store(provider_id, kind, entity_id, &payload_json, now)
            .await;
        Ok(CacheRead {
            payload_json,
            freshness: CacheFreshness::Fresh,
            refresh_error: None,
        })
    }

    async fn refresh_stale<F, Fut>(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
        stale_payload: String,
        now: i64,
        fetch: F,
    ) -> Result<CacheRead, ProviderError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<String, ProviderError>>,
    {
        match fetch().await {
            Ok(payload_json) => {
                self.store(provider_id, kind, entity_id, &payload_json, now)
                    .await;
                Ok(CacheRead {
                    payload_json,
                    freshness: CacheFreshness::Fresh,
                    refresh_error: None,
                })
            }
            Err(error) => {
                tracing::warn!(
                    error_kind = ?error.kind(),
                    "metadata refresh failed; serving stale cache entry"
                );
                Ok(CacheRead {
                    payload_json: stale_payload,
                    freshness: CacheFreshness::Stale,
                    refresh_error: Some(error.kind()),
                })
            }
        }
    }

    async fn store(
        &self,
        provider_id: &str,
        kind: CacheEntityKind,
        entity_id: &str,
        payload_json: &str,
        now: i64,
    ) {
        let entry = CacheEntry {
            provider_id: provider_id.to_owned(),
            kind,
            entity_id: entity_id.to_owned(),
            payload_json: payload_json.to_owned(),
            fetched_at: now,
        };
        match self.cache.put_metadata(&entry).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::info!(
                    entity_kind = kind.as_str(),
                    "metadata cache write skipped by size policy"
                );
            }
            Err(error) => {
                tracing::warn!(%error, "metadata cache write failed");
            }
        }
    }

    /// Deletes expired entries when the last cleanup is at least one day old.
    ///
    /// Returns `Ok(None)` when cleanup already ran within the day. The last
    /// cleanup timestamp is persisted only after a successful cleanup.
    pub async fn cleanup_if_due(&self) -> Result<Option<CachePurgeResult>, StoreError> {
        let now = self.clock.now_unix_seconds();
        let last = self
            .settings
            .get_setting(CACHE_LAST_CLEANUP_KEY)
            .await?
            .and_then(|raw| raw.trim().parse::<i64>().ok());
        if let Some(last) = last
            && now.saturating_sub(last) < DAY_SECONDS
        {
            return Ok(None);
        }
        let result = self.cache.cleanup_expired(now).await?;
        self.settings
            .set_setting(CACHE_LAST_CLEANUP_KEY, &now.to_string())
            .await?;
        Ok(Some(result))
    }

    /// Deletes every cached entry of one provider (sign-out cleanup).
    pub async fn purge_provider(&self, provider_id: &str) -> Result<CachePurgeResult, StoreError> {
        self.cache.purge_provider_cache(provider_id).await
    }

    /// Deletes every cached entry and reports removed entries and bytes.
    pub async fn clear_cache(&self) -> Result<CachePurgeResult, StoreError> {
        self.cache.purge_all_cache().await
    }

    /// Returns current cache entry count and payload bytes.
    pub async fn stats(&self) -> Result<CacheStats, StoreError> {
        self.cache.cache_stats().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

    use deezly_domain::error::ProviderError;

    use super::*;

    struct ManualClock(AtomicI64);

    impl ManualClock {
        fn new(seconds: i64) -> Self {
            Self(AtomicI64::new(seconds))
        }

        fn advance(&self, seconds: i64) {
            self.0.fetch_add(seconds, Ordering::SeqCst);
        }
    }

    impl Clock for ManualClock {
        fn now_unix_seconds(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    struct Fixture {
        store: Arc<deezly_store::SqliteStore>,
        service: MetadataCacheService,
        clock: Arc<ManualClock>,
    }

    fn fixture(start: i64) -> Fixture {
        let store = Arc::new(deezly_store::SqliteStore::open_in_memory().unwrap().store);
        let clock = Arc::new(ManualClock::new(start));
        let service = MetadataCacheService::new(
            Arc::clone(&store) as Arc<dyn MetadataCache>,
            Arc::clone(&store) as Arc<dyn SettingsStore>,
            CachePolicy::standard(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        Fixture {
            store,
            service,
            clock,
        }
    }

    async fn seed(
        store: &deezly_store::SqliteStore,
        provider: &str,
        kind: CacheEntityKind,
        id: &str,
        payload: &str,
        fetched_at: i64,
    ) {
        let inserted = store
            .put_metadata(&CacheEntry {
                provider_id: provider.to_owned(),
                kind,
                entity_id: id.to_owned(),
                payload_json: payload.to_owned(),
                fetched_at,
            })
            .await
            .unwrap();
        assert!(inserted);
    }

    #[tokio::test]
    async fn fresh_entry_is_served_without_fetching() {
        let fx = fixture(1_000_000);
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Track,
            "t1",
            "{\"title\":\"cached\"}",
            1_000_000 - 60,
        )
        .await;
        let calls = AtomicUsize::new(0);
        let read = fx
            .service
            .read_through("deezer", CacheEntityKind::Track, "t1", || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok("{\"title\":\"fetched\"}".to_owned())
            })
            .await
            .unwrap();
        assert_eq!(read.freshness, CacheFreshness::Fresh);
        assert_eq!(read.payload_json, "{\"title\":\"cached\"}");
        assert_eq!(read.refresh_error, None);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stale_entry_is_refreshed_and_replaced() {
        let fx = fixture(1_000_000);
        let ttl = i64::try_from(CachePolicy::standard().metadata_ttl.as_secs()).unwrap();
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Album,
            "a1",
            "{\"title\":\"old\"}",
            1_000_000 - ttl - 5,
        )
        .await;
        let read = fx
            .service
            .read_through("deezer", CacheEntityKind::Album, "a1", || async {
                Ok("{\"title\":\"new\"}".to_owned())
            })
            .await
            .unwrap();
        assert_eq!(read.freshness, CacheFreshness::Fresh);
        assert_eq!(read.payload_json, "{\"title\":\"new\"}");
        let cached = fx
            .store
            .get_metadata("deezer", CacheEntityKind::Album, "a1", 1_000_000 + 1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.payload_json, "{\"title\":\"new\"}");
    }

    #[tokio::test]
    async fn stale_refresh_failure_returns_stale_payload_with_kind() {
        let fx = fixture(1_000_000);
        let ttl = i64::try_from(CachePolicy::standard().metadata_ttl.as_secs()).unwrap();
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Artist,
            "ar1",
            "{\"name\":\"stale\"}",
            1_000_000 - ttl - 1,
        )
        .await;
        let read = fx
            .service
            .read_through("deezer", CacheEntityKind::Artist, "ar1", || async {
                Err(ProviderError::network(std::io::Error::other("offline")))
            })
            .await
            .unwrap();
        assert_eq!(read.freshness, CacheFreshness::Stale);
        assert_eq!(read.payload_json, "{\"name\":\"stale\"}");
        assert_eq!(read.refresh_error, Some(ProviderErrorKind::Network));
    }

    #[tokio::test]
    async fn miss_fetches_and_stores_public_metadata() {
        let fx = fixture(1_000_000);
        let read = fx
            .service
            .read_through("deezer", CacheEntityKind::PublicPlaylist, "p1", || async {
                Ok("{\"title\":\"public\"}".to_owned())
            })
            .await
            .unwrap();
        assert_eq!(read.freshness, CacheFreshness::Fresh);
        assert_eq!(fx.service.stats().await.unwrap().entries, 1);
    }

    #[tokio::test]
    async fn miss_fetch_error_is_returned_and_nothing_is_cached() {
        let fx = fixture(1_000_000);
        let result = fx
            .service
            .read_through("deezer", CacheEntityKind::Track, "t9", || async {
                Err(ProviderError::unavailable(std::io::Error::other("gone")))
            })
            .await;
        assert!(result.is_err());
        assert_eq!(fx.service.stats().await.unwrap().entries, 0);
    }

    #[tokio::test]
    async fn oversized_payload_is_not_cached_but_is_returned_fresh() {
        let fx = fixture(1_000_000);
        let oversized = format!("{{\"blob\":\"{}\"}}", "x".repeat(70 * 1024));
        let read = fx
            .service
            .read_through("deezer", CacheEntityKind::Track, "big", || async {
                Ok(oversized.clone())
            })
            .await
            .unwrap();
        assert_eq!(read.freshness, CacheFreshness::Fresh);
        assert_eq!(fx.service.stats().await.unwrap().entries, 0);
    }

    #[tokio::test]
    async fn daily_cleanup_runs_once_per_day_and_removes_expired_rows() {
        let fx = fixture(2_000_000_000);
        let stale = i64::try_from(CachePolicy::standard().stale_window.as_secs()).unwrap();
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Track,
            "gone",
            "{\"a\":1}",
            2_000_000_000 - stale - 10,
        )
        .await;
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Track,
            "kept",
            "{\"a\":2}",
            2_000_000_000 - 60,
        )
        .await;
        let first = fx.service.cleanup_if_due().await.unwrap().unwrap();
        assert_eq!(first.removed_entries, 1);
        assert_eq!(fx.service.stats().await.unwrap().entries, 1);
        assert_eq!(fx.service.cleanup_if_due().await.unwrap(), None);
        fx.clock.advance(DAY_SECONDS);
        let second = fx.service.cleanup_if_due().await.unwrap().unwrap();
        assert_eq!(second.removed_entries, 0);
    }

    #[tokio::test]
    async fn provider_purge_keeps_other_providers_and_clear_reclaims_bytes() {
        let fx = fixture(1_000_500);
        seed(
            &fx.store,
            "deezer",
            CacheEntityKind::Track,
            "t1",
            "{\"a\":1}",
            1_000_000,
        )
        .await;
        seed(
            &fx.store,
            "local",
            CacheEntityKind::Track,
            "l1",
            "{\"b\":2}",
            1_000_000,
        )
        .await;
        let purged = fx.service.purge_provider("deezer").await.unwrap();
        assert_eq!(purged.removed_entries, 1);
        assert_eq!(purged.reclaimed_bytes, 7);
        assert_eq!(fx.service.stats().await.unwrap().entries, 1);
        let cleared = fx.service.clear_cache().await.unwrap();
        assert_eq!(cleared.removed_entries, 1);
        assert_eq!(cleared.reclaimed_bytes, 7);
        assert_eq!(fx.service.stats().await.unwrap(), CacheStats::default());
    }
}
