//! Playback state machine (REQ-301 domain state).

use std::fmt;

/// Stable states of the playback state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackState {
    /// No track is loaded.
    Stopped,
    /// A track is playing.
    Playing,
    /// A track is loaded and paused.
    Paused,
}

impl fmt::Display for PlaybackState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Stopped => "stopped",
            Self::Playing => "playing",
            Self::Paused => "paused",
        })
    }
}

/// Actions accepted by the playback state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackAction {
    /// Start a track from the stopped state.
    Play,
    /// Pause a playing track.
    Pause,
    /// Resume a paused track.
    Resume,
    /// Stop playback and unload the track.
    Stop,
    /// Move the playback position.
    Seek,
    /// Replace the loaded track at position zero.
    Skip,
}

impl fmt::Display for PlaybackAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Play => "play",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Stop => "stop",
            Self::Seek => "seek",
            Self::Skip => "skip",
        })
    }
}

/// Typed errors of the playback state machine.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaybackError {
    /// The action is not valid in the current state.
    #[error("action {action} is not valid in state {state}")]
    InvalidTransition {
        /// State in which the action was attempted.
        state: PlaybackState,
        /// Action that was refused.
        action: PlaybackAction,
    },
}

/// Playback state and position, independent of audio I/O.
///
/// Transitions: `play` starts from stopped; `pause` only from playing;
/// `resume` only from paused; `stop` from playing or paused; `seek` and `skip`
/// from playing or paused. Any other transition returns `InvalidTransition`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playback {
    state: PlaybackState,
    position_ms: u64,
    duration_ms: Option<u64>,
}

impl Playback {
    /// Creates a stopped playback state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: PlaybackState::Stopped,
            position_ms: 0,
            duration_ms: None,
        }
    }

    /// Returns the current state.
    #[must_use]
    pub const fn state(&self) -> PlaybackState {
        self.state
    }

    /// Returns the playback position in milliseconds.
    #[must_use]
    pub const fn position_ms(&self) -> u64 {
        self.position_ms
    }

    /// Returns the loaded track duration in milliseconds, when known.
    #[must_use]
    pub const fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }

    /// Starts a track from the stopped state.
    pub fn play(&mut self, duration_ms: Option<u64>) -> Result<(), PlaybackError> {
        self.require(&[PlaybackState::Stopped], PlaybackAction::Play)?;
        self.state = PlaybackState::Playing;
        self.position_ms = 0;
        self.duration_ms = duration_ms;
        Ok(())
    }

    /// Pauses a playing track.
    pub fn pause(&mut self) -> Result<(), PlaybackError> {
        self.require(&[PlaybackState::Playing], PlaybackAction::Pause)?;
        self.state = PlaybackState::Paused;
        Ok(())
    }

    /// Resumes a paused track.
    pub fn resume(&mut self) -> Result<(), PlaybackError> {
        self.require(&[PlaybackState::Paused], PlaybackAction::Resume)?;
        self.state = PlaybackState::Playing;
        Ok(())
    }

    /// Stops playback and unloads the track.
    pub fn stop(&mut self) -> Result<(), PlaybackError> {
        self.require(
            &[PlaybackState::Playing, PlaybackState::Paused],
            PlaybackAction::Stop,
        )?;
        self.state = PlaybackState::Stopped;
        self.position_ms = 0;
        self.duration_ms = None;
        Ok(())
    }

    /// Moves the playback position; clamps to the known duration.
    pub fn seek(&mut self, position_ms: u64) -> Result<(), PlaybackError> {
        self.require(
            &[PlaybackState::Playing, PlaybackState::Paused],
            PlaybackAction::Seek,
        )?;
        self.position_ms = self
            .duration_ms
            .map_or(position_ms, |duration| position_ms.min(duration));
        Ok(())
    }

    /// Replaces the loaded track at position zero, keeping the play/pause state.
    pub fn skip(&mut self, duration_ms: Option<u64>) -> Result<(), PlaybackError> {
        self.require(
            &[PlaybackState::Playing, PlaybackState::Paused],
            PlaybackAction::Skip,
        )?;
        self.position_ms = 0;
        self.duration_ms = duration_ms;
        Ok(())
    }

    fn require(
        &self,
        allowed: &[PlaybackState],
        action: PlaybackAction,
    ) -> Result<(), PlaybackError> {
        if allowed.contains(&self.state) {
            Ok(())
        } else {
            Err(PlaybackError::InvalidTransition {
                state: self.state,
                action,
            })
        }
    }
}

impl Default for Playback {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invalid(state: PlaybackState, action: PlaybackAction) -> PlaybackError {
        PlaybackError::InvalidTransition { state, action }
    }

    #[test]
    fn happy_path_play_pause_resume_seek_skip_stop() {
        let mut playback = Playback::new();
        assert_eq!(playback.state(), PlaybackState::Stopped);

        playback.play(Some(180_000)).unwrap();
        assert_eq!(playback.state(), PlaybackState::Playing);
        assert_eq!(playback.position_ms(), 0);
        assert_eq!(playback.duration_ms(), Some(180_000));

        playback.seek(45_000).unwrap();
        assert_eq!(playback.position_ms(), 45_000);
        playback.seek(999_999).unwrap();
        assert_eq!(playback.position_ms(), 180_000);

        playback.pause().unwrap();
        assert_eq!(playback.state(), PlaybackState::Paused);
        assert_eq!(playback.position_ms(), 180_000);

        playback.skip(Some(60_000)).unwrap();
        assert_eq!(playback.state(), PlaybackState::Paused);
        assert_eq!(playback.position_ms(), 0);
        assert_eq!(playback.duration_ms(), Some(60_000));

        playback.resume().unwrap();
        assert_eq!(playback.state(), PlaybackState::Playing);
        playback.skip(None).unwrap();
        assert_eq!(playback.state(), PlaybackState::Playing);
        assert_eq!(playback.duration_ms(), None);

        playback.stop().unwrap();
        assert_eq!(playback.state(), PlaybackState::Stopped);
        assert_eq!(playback.position_ms(), 0);
        assert_eq!(playback.duration_ms(), None);
    }

    #[test]
    fn invalid_transitions_return_typed_errors() {
        let mut playback = Playback::new();
        assert_eq!(
            playback.pause(),
            Err(invalid(PlaybackState::Stopped, PlaybackAction::Pause))
        );
        assert_eq!(
            playback.resume(),
            Err(invalid(PlaybackState::Stopped, PlaybackAction::Resume))
        );
        assert_eq!(
            playback.stop(),
            Err(invalid(PlaybackState::Stopped, PlaybackAction::Stop))
        );
        assert_eq!(
            playback.seek(10),
            Err(invalid(PlaybackState::Stopped, PlaybackAction::Seek))
        );
        assert_eq!(
            playback.skip(None),
            Err(invalid(PlaybackState::Stopped, PlaybackAction::Skip))
        );

        playback.play(None).unwrap();
        assert_eq!(
            playback.play(None),
            Err(invalid(PlaybackState::Playing, PlaybackAction::Play))
        );
        assert_eq!(
            playback.resume(),
            Err(invalid(PlaybackState::Playing, PlaybackAction::Resume))
        );

        playback.pause().unwrap();
        assert_eq!(
            playback.pause(),
            Err(invalid(PlaybackState::Paused, PlaybackAction::Pause))
        );
        assert_eq!(
            playback.play(None),
            Err(invalid(PlaybackState::Paused, PlaybackAction::Play))
        );
    }

    #[test]
    fn seek_without_duration_accepts_any_position() {
        let mut playback = Playback::new();
        playback.play(None).unwrap();
        playback.seek(7_000).unwrap();
        assert_eq!(playback.position_ms(), 7_000);
    }
}
