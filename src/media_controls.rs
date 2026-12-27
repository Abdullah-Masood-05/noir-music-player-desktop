//! System media controls, so Bluetooth and wired headset buttons, keyboard
//! media keys and the operating system's media overlay control the player,
//! also while its window is minimised or in the background.
//!
//! Buttons are turned into the same calls the app's own buttons make, and the
//! player's state is published back whenever it changes. Without an accurate
//! state, headsets that send separate play and pause commands misbehave.

mod types;

#[cfg(target_os = "linux")]
mod mpris;
#[cfg(target_os = "linux")]
use mpris::Backend;

#[cfg(any(windows, target_os = "macos"))]
mod system;
#[cfg(any(windows, target_os = "macos"))]
use system::Backend;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
struct Backend;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl Backend {
    fn start(_: Option<isize>, _: smol::channel::Sender<Button>) -> Option<Self> {
        None
    }
    fn send(&mut self, _: Update) {}
}

use crate::app::NoirPlayerModel;
use gpui_kit::{Context, Window};
use std::path::{Path, PathBuf};
use std::time::Duration;
use types::{Button, Metadata, Playback, Status, Update};

/// What a button does, given what the player is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Nothing,
    /// The app's Play/Pause button.
    TogglePlay,
    /// Pause a song that has just run out, without restarting it.
    Halt,
    Next,
    Previous,
    /// Stop: back to the start of the song, paused.
    Rewind,
    Skip {
        forward: bool,
    },
    SeekTo(Duration),
    Volume(f32),
    Raise,
    Quit,
}

#[derive(Clone, Copy, Debug)]
struct Situation {
    loaded: bool,
    playing: bool,
    /// The song ran out and the app has not yet moved on.
    finished: bool,
    position: Duration,
    duration: Option<Duration>,
}

fn action(button: Button, now: Situation) -> Action {
    match button {
        // Play and Pause name the state wanted, so repeating one does nothing.
        // With nothing loaded Play does what the Play button does.
        Button::Play if now.playing => Action::Nothing,
        Button::Play => Action::TogglePlay,
        Button::Pause if !now.playing => Action::Nothing,
        Button::Pause if now.finished => Action::Halt,
        Button::Pause | Button::Toggle => Action::TogglePlay,
        Button::Next => Action::Next,
        Button::Previous => Action::Previous,
        Button::Stop if now.loaded => Action::Rewind,
        Button::SeekStep { forward } if now.loaded => Action::Skip { forward },
        Button::SeekTo(position) if now.loaded => Action::SeekTo(position),
        Button::SeekBy { forward, offset } if now.loaded => {
            if !forward {
                return Action::SeekTo(now.position.saturating_sub(offset));
            }
            let target = now.position.saturating_add(offset);
            // MPRIS: seeking past the end acts like Next.
            if now.duration.is_some_and(|duration| target > duration) {
                Action::Next
            } else {
                Action::SeekTo(target)
            }
        }
        Button::Volume(volume) if volume.is_finite() => {
            Action::Volume(volume.clamp(0.0, 1.0) as f32)
        }
        Button::Raise => Action::Raise,
        Button::Quit => Action::Quit,
        Button::Stop
        | Button::SeekStep { .. }
        | Button::SeekTo(_)
        | Button::SeekBy { .. }
        | Button::Volume(_) => Action::Nothing,
    }
}

/// The parts of the player's state whose changes are worth publishing. The
/// position is deliberately not one: it advances on its own.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    status: Status,
    track: Option<PathBuf>,
    has_art: bool,
    duration: Option<Duration>,
    /// Moves whenever the player loads or seeks.
    epoch: u64,
    volume: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Changes {
    metadata: bool,
    playback: bool,
    seeked: bool,
    volume: bool,
}

fn changes(last: Option<&Snapshot>, next: &Snapshot) -> Changes {
    let Some(last) = last else {
        // Nothing is announced until a song has been loaded.
        let loaded = next.track.is_some();
        return Changes {
            metadata: loaded,
            playback: loaded,
            seeked: false,
            volume: loaded,
        };
    };
    let metadata =
        last.track != next.track || last.has_art != next.has_art || last.duration != next.duration;
    Changes {
        metadata,
        playback: metadata || last.status != next.status || last.epoch != next.epoch,
        seeked: last.track == next.track && last.epoch != next.epoch,
        volume: last.volume != next.volume,
    }
}

/// The cover's URL: Windows takes the plain path after `file://`, the others a
/// properly escaped URL.
fn cover_url(path: &Path, windows: bool) -> String {
    let path = path.to_string_lossy();
    if windows {
        return format!("file://{path}");
    }
    let escaped: Vec<_> = path
        .split('/')
        .map(|part| urlencoding::encode(part))
        .collect();
    format!("file://{}", escaped.join("/"))
}

fn art_folder() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("noir-player").join("media-art"))
}

/// Writes the song's cover, or the app's logo, where the system can read it.
/// Each gets a new name, since shells cache by URL; only the last two stay.
fn write_cover(folder: &Path, number: u64, artwork: Option<&[u8]>) -> Option<PathBuf> {
    let bytes = artwork.unwrap_or(include_bytes!("../Noir_Player_Logo.png"));
    let extension = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else {
        "jpg"
    };
    std::fs::create_dir_all(folder).ok()?;
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let keep = entry
            .path()
            .file_stem()
            .and_then(|stem| stem.to_str()?.strip_prefix("cover-")?.parse::<u64>().ok())
            .is_some_and(|other| other + 1 == number);
        if !keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let path = folder.join(format!("cover-{number}.{extension}"));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

/// The connection to the operating system's media controls.
pub struct MediaSession {
    backend: Backend,
    last: Option<Snapshot>,
    /// The last metadata sent, to add the cover to once it is written.
    metadata: Metadata,
    cover_number: u64,
}

fn window_handle(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Opens the media session and starts following the player. Returns `None`,
/// and the app carries on without it, where the system offers none.
pub fn start(window: &mut Window, cx: &mut Context<NoirPlayerModel>) -> Option<MediaSession> {
    let (sender, buttons) = smol::channel::unbounded();
    let backend = Backend::start(window_handle(window), sender)?;
    cx.spawn_in(window, async move |this, cx| {
        while let Ok(button) = buttons.recv().await {
            let handled = this.update_in(cx, |this, window, cx| {
                this.press_media_button(button, window, cx)
            });
            if handled.is_err() {
                break;
            }
        }
    })
    .detach();
    cx.observe_self(|this, cx| this.publish_media_state(cx))
        .detach();
    Some(MediaSession {
        backend,
        last: None,
        metadata: Metadata::default(),
        cover_number: 0,
    })
}

impl NoirPlayerModel {
    fn press_media_button(&mut self, button: Button, window: &mut Window, cx: &mut Context<Self>) {
        let now = Situation {
            loaded: self.current.is_some(),
            playing: self.is_playing,
            finished: self.player.is_finished(),
            position: self.player.position(),
            duration: self.player.duration(),
        };
        match action(button, now) {
            Action::Nothing => {}
            Action::TogglePlay => self.toggle_play(cx),
            Action::Halt => self.stop_playback(cx),
            Action::Next => self.next(cx),
            Action::Previous => self.prev(cx),
            Action::Rewind => {
                self.cancel_preparing_audio(cx);
                self.stop_at_start(cx);
            }
            Action::Skip { forward: true } => self.skip_forward(cx),
            Action::Skip { forward: false } => self.skip_backward(cx),
            Action::SeekTo(position) => self.seek_to(position, cx),
            Action::Volume(volume) => self.set_volume(volume, cx),
            Action::Raise => window.activate_window(),
            Action::Quit => cx.quit(),
        }
    }

    /// Runs after every change to the model, including each playback tick, so
    /// it does nothing unless something the system shows has changed.
    fn publish_media_state(&mut self, cx: &mut Context<Self>) {
        let track = self.current.and_then(|index| self.tracks.get(index));
        let next = Snapshot {
            status: match track {
                None => Status::Stopped,
                Some(_) if self.is_playing => Status::Playing,
                Some(_) => Status::Paused,
            },
            track: track.map(|track| track.path.clone()),
            has_art: track.is_some_and(|track| track.artwork.is_some()),
            duration: track.and_then(|track| {
                self.player
                    .duration()
                    .or(Some(track.duration).filter(|duration| !duration.is_zero()))
            }),
            epoch: self.player.position_epoch(),
            volume: self.volume,
        };
        let Some(session) = self.media_controls.as_mut() else {
            return;
        };
        if session.last.as_ref() == Some(&next) {
            return;
        }
        let changed = changes(session.last.as_ref(), &next);
        let mut update = Update {
            metadata: None,
            playback: changed.playback.then(|| Playback {
                status: next.status,
                position: self.player.position(),
                seeked: changed.seeked,
            }),
            volume: changed.volume.then_some(f64::from(next.volume)),
        };
        let mut cover = None;
        if changed.metadata {
            session.metadata = match track {
                Some(track) => Metadata {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    duration: next.duration,
                    cover_url: None,
                },
                None => Metadata::default(),
            };
            session.cover_number += 1;
            update.metadata = Some(session.metadata.clone());
            cover = track.map(|track| (session.cover_number, track.artwork.clone()));
        }
        let was_announced = session.last.is_some() || next.track.is_some();
        session.last = was_announced.then_some(next);
        if update != Update::default() {
            session.backend.send(update);
        }
        let Some((number, artwork)) = cover else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let path = cx
                .background_executor()
                .spawn(async move { write_cover(&art_folder()?, number, artwork.as_deref()) })
                .await;
            let Some(path) = path else {
                return;
            };
            // Not `notify`: nothing on screen changed.
            let _ = this.update(cx, |this, _| {
                let Some(session) = this.media_controls.as_mut() else {
                    return;
                };
                if session.cover_number != number {
                    return;
                }
                session.metadata.cover_url = Some(cover_url(&path, cfg!(windows)));
                session.backend.send(Update {
                    metadata: Some(session.metadata.clone()),
                    // Windows and macOS rebuild the timeline with the metadata.
                    playback: session.last.as_ref().map(|last| Playback {
                        status: last.status,
                        position: this.player.position(),
                        seeked: false,
                    }),
                    volume: None,
                });
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn situation(loaded: bool, playing: bool) -> Situation {
        Situation {
            loaded,
            playing,
            finished: false,
            position: 10 * SECOND,
            duration: Some(60 * SECOND),
        }
    }

    #[test]
    fn play_and_pause_are_not_toggles() {
        let playing = situation(true, true);
        let paused = situation(true, false);
        assert_eq!(action(Button::Play, playing), Action::Nothing);
        assert_eq!(action(Button::Pause, paused), Action::Nothing);
        assert_eq!(action(Button::Play, paused), Action::TogglePlay);
        assert_eq!(action(Button::Pause, playing), Action::TogglePlay);
        assert_eq!(action(Button::Toggle, playing), Action::TogglePlay);
        assert_eq!(action(Button::Toggle, paused), Action::TogglePlay);
    }

    #[test]
    fn pausing_a_song_that_just_ran_out_does_not_restart_it() {
        let ran_out = Situation {
            finished: true,
            ..situation(true, true)
        };
        assert_eq!(action(Button::Pause, ran_out), Action::Halt);
    }

    #[test]
    fn with_nothing_loaded_play_is_the_play_button_and_the_rest_do_nothing() {
        let empty = situation(false, false);
        assert_eq!(action(Button::Play, empty), Action::TogglePlay);
        for button in [
            Button::Pause,
            Button::Stop,
            Button::SeekTo(SECOND),
            Button::SeekStep { forward: true },
        ] {
            assert_eq!(action(button, empty), Action::Nothing, "{button:?}");
        }
    }

    #[test]
    fn relative_seeks_start_from_the_position_and_end_in_next() {
        let now = situation(true, true);
        let by = |forward, seconds| Button::SeekBy {
            forward,
            offset: seconds * SECOND,
        };
        assert_eq!(action(by(true, 5), now), Action::SeekTo(15 * SECOND));
        assert_eq!(action(by(false, 30), now), Action::SeekTo(Duration::ZERO));
        assert_eq!(action(by(true, 51), now), Action::Next);
    }

    #[test]
    fn volume_requests_are_clamped() {
        let now = situation(true, true);
        assert_eq!(action(Button::Volume(2.0), now), Action::Volume(1.0));
        assert_eq!(action(Button::Volume(f64::NAN), now), Action::Nothing);
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            status: Status::Playing,
            track: Some(PathBuf::from("a.mp3")),
            has_art: false,
            duration: Some(60 * SECOND),
            epoch: 1,
            volume: 0.5,
        }
    }

    #[test]
    fn nothing_is_published_before_a_song_is_loaded_or_while_one_plays_on() {
        let empty = Snapshot {
            status: Status::Stopped,
            track: None,
            duration: None,
            epoch: 0,
            ..snapshot()
        };
        assert_eq!(changes(None, &empty), Changes::default());
        assert_eq!(changes(Some(&snapshot()), &snapshot()), Changes::default());
        assert!(changes(None, &snapshot()).metadata);
    }

    #[test]
    fn pause_and_seek_republish_the_position_without_the_metadata() {
        let paused = Snapshot {
            status: Status::Paused,
            ..snapshot()
        };
        let change = changes(Some(&snapshot()), &paused);
        assert!(change.playback && !change.metadata && !change.seeked);

        let seeked = Snapshot {
            epoch: 2,
            ..snapshot()
        };
        let change = changes(Some(&snapshot()), &seeked);
        assert!(change.playback && change.seeked && !change.metadata);
    }

    #[test]
    fn a_new_song_or_late_cover_republishes_the_metadata() {
        let other = Snapshot {
            track: Some(PathBuf::from("b.mp3")),
            epoch: 2,
            ..snapshot()
        };
        let change = changes(Some(&snapshot()), &other);
        assert!(change.metadata && change.playback && !change.seeked);

        let art = Snapshot {
            has_art: true,
            ..snapshot()
        };
        assert!(changes(Some(&snapshot()), &art).metadata);
    }

    #[test]
    fn cover_urls_suit_the_platform() {
        assert_eq!(
            cover_url(Path::new(r"C:\a b\c.jpg"), true),
            r"file://C:\a b\c.jpg"
        );
        assert_eq!(
            cover_url(Path::new("/home/a b/#1.jpg"), false),
            "file:///home/a%20b/%231.jpg"
        );
    }

    #[test]
    fn only_the_newest_two_covers_are_kept() {
        let folder = std::env::temp_dir().join(format!("noir-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for number in 1..=3 {
            assert!(write_cover(&folder, number, Some(b"jpeg")).is_some());
        }
        let mut names: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["cover-2.jpg", "cover-3.jpg"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
