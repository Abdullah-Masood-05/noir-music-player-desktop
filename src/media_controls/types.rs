//! What passes between the app and the platform backends.

use std::time::Duration;

/// A request from the operating system: a headset or keyboard button, or the
/// media overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
// Each platform sends its own subset.
#[allow(dead_code)]
pub enum Button {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    /// Skip by the app's own seek interval.
    SeekStep {
        forward: bool,
    },
    SeekBy {
        forward: bool,
        offset: Duration,
    },
    SeekTo(Duration),
    Volume(f64),
    Raise,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// The loaded song. Empty strings and no duration when nothing is loaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<Duration>,
    /// Cover art as a URL in the form this platform's controls read.
    pub cover_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    pub status: Status,
    pub position: Duration,
    /// The position jumped within the same song.
    pub seeked: bool,
}

/// What changed since the last publish; `None` parts are left as they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub metadata: Option<Metadata>,
    pub playback: Option<Playback>,
    /// Only MPRIS publishes the volume.
    pub volume: Option<f64>,
}
