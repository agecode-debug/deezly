//! Local favourites: an insertion-ordered set of track identifiers.

use crate::ids::TrackId;

/// Local favourite tracks kept in insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Favourites {
    tracks: Vec<TrackId>,
}

impl Favourites {
    /// Creates an empty favourites list.
    #[must_use]
    pub const fn new() -> Self {
        Self { tracks: Vec::new() }
    }

    /// Adds a track; returns true when it was not already present.
    pub fn add(&mut self, track_id: TrackId) -> bool {
        if self.contains(&track_id) {
            return false;
        }
        self.tracks.push(track_id);
        true
    }

    /// Removes a track; returns true when it was present.
    pub fn remove(&mut self, track_id: &TrackId) -> bool {
        let Some(index) = self
            .tracks
            .iter()
            .position(|candidate| candidate == track_id)
        else {
            return false;
        };
        self.tracks.remove(index);
        true
    }

    /// Returns true when the track is a favourite.
    #[must_use]
    pub fn contains(&self, track_id: &TrackId) -> bool {
        self.tracks.contains(track_id)
    }

    /// Returns the favourite tracks in insertion order.
    #[must_use]
    pub fn tracks(&self) -> &[TrackId] {
        &self.tracks
    }

    /// Returns the number of favourite tracks.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.tracks.len()
    }

    /// Returns true when there is no favourite track.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_is_idempotent_and_remove_reports_membership() {
        let mut favourites = Favourites::new();
        assert!(favourites.add(TrackId::new("a")));
        assert!(!favourites.add(TrackId::new("a")));
        assert!(favourites.add(TrackId::new("b")));
        assert_eq!(favourites.len(), 2);
        assert!(favourites.contains(&TrackId::new("a")));
        assert_eq!(favourites.tracks(), &[TrackId::new("a"), TrackId::new("b")]);
        assert!(favourites.remove(&TrackId::new("a")));
        assert!(!favourites.remove(&TrackId::new("a")));
        assert_eq!(favourites.tracks(), &[TrackId::new("b")]);
        assert!(!favourites.is_empty());
    }
}
