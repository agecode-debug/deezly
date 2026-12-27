//! Local playlist rules (REQ-403): title validation and ordered tracks.

use crate::ids::TrackId;

/// Maximum length of a local playlist title, in characters.
pub const MAX_PLAYLIST_TITLE_CHARS: usize = 100;

/// Errors returned by local playlist rules.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaylistRuleError {
    /// The title is empty after trimming.
    #[error("playlist title is empty")]
    EmptyTitle,
    /// The trimmed title exceeds the allowed length.
    #[error("playlist title exceeds {max} characters")]
    TitleTooLong {
        /// Maximum number of characters.
        max: usize,
    },
    /// The title contains a control character.
    #[error("playlist title contains a control character")]
    TitleHasControlCharacter,
    /// The track is already in the playlist.
    #[error("track {0} is already in the playlist")]
    DuplicateTrack(TrackId),
    /// The track is not in the playlist.
    #[error("track {0} is not in the playlist")]
    TrackNotInPlaylist(TrackId),
    /// A requested position is outside `0..len`.
    #[error("playlist index {index} is out of range for {len} tracks")]
    IndexOutOfRange {
        /// Requested position.
        index: usize,
        /// Number of tracks in the playlist.
        len: usize,
    },
}

/// Validates and normalises a local playlist title.
///
/// The title is trimmed before checks; empty titles, titles longer than
/// [`MAX_PLAYLIST_TITLE_CHARS`] characters, and titles with control
/// characters are rejected. Returns the trimmed title.
pub fn validate_title(title: &str) -> Result<String, PlaylistRuleError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(PlaylistRuleError::EmptyTitle);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(PlaylistRuleError::TitleHasControlCharacter);
    }
    if trimmed.chars().count() > MAX_PLAYLIST_TITLE_CHARS {
        return Err(PlaylistRuleError::TitleTooLong {
            max: MAX_PLAYLIST_TITLE_CHARS,
        });
    }
    Ok(trimmed.to_owned())
}

/// Appends a track to a local playlist; duplicates are rejected.
pub fn add_track(tracks: &mut Vec<TrackId>, track_id: TrackId) -> Result<(), PlaylistRuleError> {
    if tracks.contains(&track_id) {
        return Err(PlaylistRuleError::DuplicateTrack(track_id));
    }
    tracks.push(track_id);
    Ok(())
}

/// Removes a track from a local playlist, keeping the order of the others.
pub fn remove_track(
    tracks: &mut Vec<TrackId>,
    track_id: &TrackId,
) -> Result<(), PlaylistRuleError> {
    let Some(index) = tracks.iter().position(|candidate| candidate == track_id) else {
        return Err(PlaylistRuleError::TrackNotInPlaylist(track_id.clone()));
    };
    tracks.remove(index);
    Ok(())
}

/// Moves a track to a new zero-based position, keeping the order of the others.
pub fn reorder_track(
    tracks: &mut Vec<TrackId>,
    track_id: &TrackId,
    new_index: usize,
) -> Result<(), PlaylistRuleError> {
    if new_index >= tracks.len() {
        return Err(PlaylistRuleError::IndexOutOfRange {
            index: new_index,
            len: tracks.len(),
        });
    }
    let Some(from) = tracks.iter().position(|candidate| candidate == track_id) else {
        return Err(PlaylistRuleError::TrackNotInPlaylist(track_id.clone()));
    };
    if from != new_index {
        let moved = tracks.remove(from);
        tracks.insert(new_index, moved);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn id(value: &str) -> TrackId {
        TrackId::new(value)
    }

    #[test]
    fn title_validation_trims_and_rejects_bad_input() {
        assert_eq!(validate_title("  Road trip  ").unwrap(), "Road trip");
        assert_eq!(validate_title(" \t "), Err(PlaylistRuleError::EmptyTitle));
        assert_eq!(
            validate_title("bad\nline"),
            Err(PlaylistRuleError::TitleHasControlCharacter)
        );
        let long = "x".repeat(MAX_PLAYLIST_TITLE_CHARS + 1);
        assert_eq!(
            validate_title(&long),
            Err(PlaylistRuleError::TitleTooLong {
                max: MAX_PLAYLIST_TITLE_CHARS
            })
        );
        let exact = "é".repeat(MAX_PLAYLIST_TITLE_CHARS);
        assert_eq!(
            validate_title(&exact).unwrap().chars().count(),
            MAX_PLAYLIST_TITLE_CHARS
        );
    }

    #[test]
    fn add_remove_and_reorder_tracks() {
        let mut tracks = Vec::new();
        add_track(&mut tracks, id("a")).unwrap();
        add_track(&mut tracks, id("b")).unwrap();
        add_track(&mut tracks, id("c")).unwrap();
        assert_eq!(
            add_track(&mut tracks, id("a")),
            Err(PlaylistRuleError::DuplicateTrack(id("a")))
        );
        reorder_track(&mut tracks, &id("a"), 2).unwrap();
        assert_eq!(tracks, vec![id("b"), id("c"), id("a")]);
        remove_track(&mut tracks, &id("c")).unwrap();
        assert_eq!(tracks, vec![id("b"), id("a")]);
        assert_eq!(
            remove_track(&mut tracks, &id("c")),
            Err(PlaylistRuleError::TrackNotInPlaylist(id("c")))
        );
        assert_eq!(
            reorder_track(&mut tracks, &id("b"), 2),
            Err(PlaylistRuleError::IndexOutOfRange { index: 2, len: 2 })
        );
        assert_eq!(
            reorder_track(&mut tracks, &id("z"), 0),
            Err(PlaylistRuleError::TrackNotInPlaylist(id("z")))
        );
    }

    proptest! {
        #[test]
        fn reorder_preserves_items_and_places_track_at_target(
            len in 1_usize..=12,
            from_pick in any::<prop::sample::Index>(),
            to_pick in any::<prop::sample::Index>(),
        ) {
            let mut tracks: Vec<TrackId> = (0..len).map(|index| id(&format!("t{index}"))).collect();
            let from = from_pick.index(len);
            let to = to_pick.index(len);
            let moved = tracks[from].clone();
            let mut expected = tracks.clone();
            expected.remove(from);
            expected.insert(to, moved.clone());
            reorder_track(&mut tracks, &moved, to).unwrap();
            prop_assert_eq!(tracks, expected);
        }
    }
}
