//! Versioned queue snapshot document persisted by the local store (REQ-405, ADR 0009).

use serde::{Deserialize, Serialize};

use crate::ids::TrackId;
use crate::model::{RepeatMode, Track};

/// Schema version of the queue snapshot document.
pub const QUEUE_SNAPSHOT_VERSION: u32 = 1;

/// Queue entry stored in a snapshot: provider, track identifier, and display metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    /// Identifier of the provider that owns the track.
    pub provider_id: String,
    /// Track identifier inside the provider.
    pub track_id: TrackId,
    /// Display title captured when the item was queued.
    pub title: String,
    /// Display artist captured when the item was queued.
    pub artist: String,
}

impl QueueItem {
    /// Captures a queue entry from a provider identifier and track metadata.
    #[must_use]
    pub fn from_track(provider_id: impl Into<String>, track: &Track) -> Self {
        Self {
            provider_id: provider_id.into(),
            track_id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
        }
    }
}

/// Queue and playback position saved at launch, pause, seek, and quit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueSnapshot {
    /// Document schema version ([`QUEUE_SNAPSHOT_VERSION`]).
    pub version: u32,
    /// Queue items in play order.
    pub items: Vec<QueueItem>,
    /// Index of the current item, if the queue is not empty.
    pub current_index: Option<usize>,
    /// Playback position in milliseconds.
    pub position_ms: u64,
    /// Whether shuffle was enabled.
    pub shuffle: bool,
    /// Repeat mode.
    pub repeat: RepeatMode,
}

impl QueueSnapshot {
    /// Validates the document version and current index bounds.
    pub const fn validate(&self) -> Result<(), SnapshotError> {
        if self.version != QUEUE_SNAPSHOT_VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                found: self.version,
                supported: QUEUE_SNAPSHOT_VERSION,
            });
        }
        if let Some(index) = self.current_index
            && index >= self.items.len()
        {
            return Err(SnapshotError::CurrentIndexOutOfRange {
                index,
                len: self.items.len(),
            });
        }
        Ok(())
    }
}

/// Errors found while validating a queue snapshot document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    /// The document uses a schema version this build does not know.
    #[error("unsupported queue snapshot version {found}; supported version is {supported}")]
    UnsupportedVersion {
        /// Version found in the document.
        found: u32,
        /// Version supported by this build.
        supported: u32,
    },
    /// The current index points past the end of the item list.
    #[error("queue snapshot current index {index} is out of range for {len} items")]
    CurrentIndexOutOfRange {
        /// Index found in the document.
        index: usize,
        /// Number of items in the document.
        len: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(current_index: Option<usize>, items: usize) -> QueueSnapshot {
        QueueSnapshot {
            version: QUEUE_SNAPSHOT_VERSION,
            items: (0..items)
                .map(|index| QueueItem {
                    provider_id: "fake".to_owned(),
                    track_id: TrackId::new(format!("track-{index}")),
                    title: format!("Title {index}"),
                    artist: "Artist".to_owned(),
                })
                .collect(),
            current_index,
            position_ms: 1500,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    #[test]
    fn valid_snapshot_passes_and_round_trips() {
        let value = snapshot(Some(1), 2);
        assert!(value.validate().is_ok());
        let json = serde_json::to_string(&value).unwrap();
        let back: QueueSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, value);
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let mut value = snapshot(None, 0);
        value.version = 2;
        assert_eq!(
            value.validate(),
            Err(SnapshotError::UnsupportedVersion {
                found: 2,
                supported: QUEUE_SNAPSHOT_VERSION
            })
        );
    }

    #[test]
    fn out_of_range_current_index_is_rejected() {
        let value = snapshot(Some(2), 2);
        assert_eq!(
            value.validate(),
            Err(SnapshotError::CurrentIndexOutOfRange { index: 2, len: 2 })
        );
    }
}
