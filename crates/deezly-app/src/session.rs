//! Session expiry and sign-out orchestration (REQ-601, REQ-604, TM-20).
//!
//! On an `AuthExpired` provider error the service asks for sign-in once per
//! expiry cycle and deletes the stored credential only when the in-memory
//! Deezer session is really gone: a `401` from the public catalogue API keeps
//! the authenticated session and its stored credential, while the error still
//! prompts sign-in (resolution recorded in `STATE.md`, session 18). Sign-out
//! clears the in-memory session, deletes the provider credential and removes
//! the provider's entries from the queue snapshot while leaving local
//! playlists, local favourites and the local library index untouched.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deezly_domain::credential::{CredentialError, CredentialStore};
use deezly_domain::error::{ProviderError, ProviderErrorKind};
use deezly_domain::ids::ProviderId;
use deezly_domain::provider::MusicProvider;
use deezly_domain::snapshot::QueueSnapshot;
use deezly_domain::store::{QueueSnapshotStore, StoreError};
use deezly_provider_deezer::DeezerProvider;

/// Action the application takes after a provider error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    /// No session action is needed.
    None,
    /// The session expired or the provider rejected the request as
    /// unauthenticated; ask the listener to sign in again.
    SignInRequired {
        /// True when the stored credential was deleted because the in-memory
        /// session was already gone.
        credential_deleted: bool,
        /// True only for the first expiry of the current cycle, so the
        /// application asks sign-in once and does not loop on prompts.
        prompt: bool,
    },
}

/// Errors reported by sign-out cleanup.
#[derive(Debug, thiserror::Error)]
pub enum SignOutError {
    /// Deleting the provider's stored credentials failed.
    #[error("credential deletion failed: {0}")]
    Credential(#[from] CredentialError),
    /// Cleaning the queue snapshot failed.
    #[error("queue snapshot cleanup failed: {0}")]
    Store(#[from] StoreError),
}

/// Session and sign-out coordination for the application.
pub struct SessionService {
    credentials: Arc<dyn CredentialStore>,
    queue_snapshots: Arc<dyn QueueSnapshotStore>,
    sign_in_prompted: AtomicBool,
}

impl fmt::Debug for SessionService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionService")
            .finish_non_exhaustive()
    }
}

impl SessionService {
    /// Creates the service over the credential store and queue snapshot store.
    #[must_use]
    pub fn new(
        credentials: Arc<dyn CredentialStore>,
        queue_snapshots: Arc<dyn QueueSnapshotStore>,
    ) -> Self {
        Self {
            credentials,
            queue_snapshots,
            sign_in_prompted: AtomicBool::new(false),
        }
    }

    /// Marks a successful sign-in, so the next expiry asks for sign-in again.
    pub fn mark_signed_in(&self) {
        self.sign_in_prompted.store(false, Ordering::Release);
    }

    /// Handles a provider error once; never retries the failed operation.
    ///
    /// For `AuthExpired`, the stored credential is deleted only when
    /// `provider.is_authenticated()` is false. A real expiry (credential
    /// deleted) requests the sign-in prompt once per expiry cycle until
    /// [`Self::mark_signed_in`] is called. A public-only auth error keeps the
    /// live session and reports `prompt=true` without consuming that cycle, so
    /// the next real expiry still prompts.
    pub fn on_provider_error(
        &self,
        provider: &DeezerProvider,
        error: &ProviderError,
    ) -> Result<SessionAction, CredentialError> {
        if error.kind() != ProviderErrorKind::AuthExpired {
            return Ok(SessionAction::None);
        }
        let credential_deleted = if provider.is_authenticated() {
            false
        } else {
            let provider_id = ProviderId::new(provider.id());
            self.credentials.delete_provider(&provider_id)?;
            true
        };
        let prompt = if credential_deleted {
            !self.sign_in_prompted.swap(true, Ordering::AcqRel)
        } else {
            true
        };
        Ok(SessionAction::SignInRequired {
            credential_deleted,
            prompt,
        })
    }

    /// Signs out of the Deezer provider (REQ-601, TM-20).
    ///
    /// Clears the in-memory provider session, deletes every stored credential
    /// of the provider and removes the provider's entries from the queue
    /// snapshot. Local playlists, local favourites and the local library index
    /// are not touched. Both credential deletion and queue cleanup are
    /// attempted; the credential error is returned first when both fail.
    pub async fn sign_out(&self, provider: &DeezerProvider) -> Result<(), SignOutError> {
        provider.clear_session().await;
        let provider_id = ProviderId::new(provider.id());
        let credential_result = self.credentials.delete_provider(&provider_id);
        let queue_result = self.remove_provider_from_queue(provider.id()).await;
        self.sign_in_prompted.store(false, Ordering::Release);
        credential_result?;
        queue_result?;
        Ok(())
    }

    async fn remove_provider_from_queue(&self, provider_id: &str) -> Result<(), StoreError> {
        let Some(snapshot) = self.queue_snapshots.load_queue_snapshot().await? else {
            return Ok(());
        };
        let cleaned = remove_provider_items(&snapshot, provider_id);
        if cleaned.items.is_empty() {
            self.queue_snapshots.clear_queue_snapshot().await
        } else {
            self.queue_snapshots.save_queue_snapshot(&cleaned).await
        }
    }
}

/// Removes every queue entry owned by `provider_id` from a snapshot.
///
/// Other providers keep their order. A `current_index` pointing at a kept
/// entry is adjusted to that entry's new position and the playback position
/// is preserved; when the current entry is removed (or the index was invalid),
/// `current_index` becomes `None` and the position resets to zero. Shuffle and
/// repeat modes are preserved.
#[must_use]
pub fn remove_provider_items(snapshot: &QueueSnapshot, provider_id: &str) -> QueueSnapshot {
    let valid_current = snapshot
        .current_index
        .filter(|index| *index < snapshot.items.len());
    let current_removed = valid_current.is_some_and(|index| {
        snapshot
            .items
            .get(index)
            .is_some_and(|item| item.provider_id == provider_id)
    });
    let mut kept_before_current = 0usize;
    let mut items = Vec::with_capacity(snapshot.items.len());
    for (index, item) in snapshot.items.iter().enumerate() {
        if item.provider_id == provider_id {
            continue;
        }
        if valid_current.is_some_and(|current| index < current) {
            kept_before_current += 1;
        }
        items.push(item.clone());
    }
    let (current_index, position_ms) = match valid_current {
        Some(_) if current_removed => (None, 0),
        Some(_) => (Some(kept_before_current), snapshot.position_ms),
        None if snapshot.current_index.is_some() => (None, 0),
        None => (None, snapshot.position_ms),
    };
    QueueSnapshot {
        version: snapshot.version,
        items,
        current_index,
        position_ms,
        shuffle: snapshot.shuffle,
        repeat: snapshot.repeat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_domain::ids::TrackId;
    use deezly_domain::model::RepeatMode;
    use deezly_domain::snapshot::{QUEUE_SNAPSHOT_VERSION, QueueItem};

    fn item(provider: &str, track: &str) -> QueueItem {
        QueueItem {
            provider_id: provider.to_owned(),
            track_id: TrackId::new(track),
            title: track.to_owned(),
            artist: "Artist".to_owned(),
        }
    }

    fn snapshot(current_index: Option<usize>) -> QueueSnapshot {
        QueueSnapshot {
            version: QUEUE_SNAPSHOT_VERSION,
            items: vec![
                item("local", "local-1"),
                item("deezer", "deezer-1"),
                item("local", "local-2"),
                item("deezer", "deezer-2"),
            ],
            current_index,
            position_ms: 12_345,
            shuffle: true,
            repeat: RepeatMode::All,
        }
    }

    #[test]
    fn removes_only_the_provider_and_adjusts_a_kept_current_index() {
        let cleaned = remove_provider_items(&snapshot(Some(2)), "deezer");
        let ids: Vec<&str> = cleaned
            .items
            .iter()
            .map(|entry| entry.track_id.as_str())
            .collect();
        assert_eq!(ids, ["local-1", "local-2"]);
        assert_eq!(cleaned.current_index, Some(1));
        assert_eq!(cleaned.position_ms, 12_345);
        assert!(cleaned.shuffle);
        assert_eq!(cleaned.repeat, RepeatMode::All);
        assert_eq!(cleaned.version, QUEUE_SNAPSHOT_VERSION);
        assert!(cleaned.validate().is_ok());
    }

    #[test]
    fn removing_the_current_entry_clears_index_and_position() {
        let cleaned = remove_provider_items(&snapshot(Some(1)), "deezer");
        assert_eq!(cleaned.items.len(), 2);
        assert_eq!(cleaned.current_index, None);
        assert_eq!(cleaned.position_ms, 0);
        assert!(cleaned.validate().is_ok());
    }

    #[test]
    fn removing_every_entry_leaves_a_valid_empty_snapshot() {
        let mut only_deezer = snapshot(Some(0));
        only_deezer
            .items
            .retain(|entry| entry.provider_id == "deezer");
        let cleaned = remove_provider_items(&only_deezer, "deezer");
        assert_eq!(cleaned.items.len(), 0);
        assert_eq!(cleaned.current_index, None);
        assert!(cleaned.validate().is_ok());
    }

    #[test]
    fn out_of_range_current_index_is_cleared_and_no_current_keeps_position() {
        let invalid = remove_provider_items(&snapshot(Some(9)), "deezer");
        assert_eq!(invalid.current_index, None);
        assert_eq!(invalid.position_ms, 0);
        let none = remove_provider_items(&snapshot(None), "deezer");
        assert_eq!(none.current_index, None);
        assert_eq!(none.position_ms, 12_345);
        assert_eq!(none.items.len(), 2);
    }
}
