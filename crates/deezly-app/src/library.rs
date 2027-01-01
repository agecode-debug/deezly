//! Application service for local favourites through the store port (REQ-404).

use std::fmt;
use std::sync::Arc;

use deezly_domain::ids::TrackId;
use deezly_domain::store::{LocalFavouritesStore, StoreError};

/// Local favourites operations exposed to the interface.
pub struct LocalFavouritesService {
    store: Arc<dyn LocalFavouritesStore>,
}

impl fmt::Debug for LocalFavouritesService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocalFavouritesService")
            .finish_non_exhaustive()
    }
}

impl LocalFavouritesService {
    /// Creates the service over the local store port.
    #[must_use]
    pub fn new(store: Arc<dyn LocalFavouritesStore>) -> Self {
        Self { store }
    }

    /// Lists favourite local track identifiers in insertion order.
    pub async fn list(&self) -> Result<Vec<TrackId>, StoreError> {
        self.store.list_local_favourites().await
    }

    /// Reports whether a local track is a favourite.
    pub async fn is_favourite(&self, track_id: &TrackId) -> Result<bool, StoreError> {
        self.store.is_local_favourite(track_id).await
    }

    /// Adds or removes a local favourite.
    pub async fn set_favourite(
        &self,
        track_id: &TrackId,
        favourite: bool,
    ) -> Result<(), StoreError> {
        self.store.set_local_favourite(track_id, favourite).await
    }
}
