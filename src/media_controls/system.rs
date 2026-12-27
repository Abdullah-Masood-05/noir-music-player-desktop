//! Windows (System Media Transport Controls) and macOS (Now Playing and the
//! remote command centre), through `souvlaki`.

use super::types::{Button, Metadata, Status, Update};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

fn button(event: MediaControlEvent) -> Option<Button> {
    let forward = |direction| direction == SeekDirection::Forward;
    Some(match event {
        MediaControlEvent::Play => Button::Play,
        MediaControlEvent::Pause => Button::Pause,
        MediaControlEvent::Toggle => Button::Toggle,
        MediaControlEvent::Next => Button::Next,
        MediaControlEvent::Previous => Button::Previous,
        MediaControlEvent::Stop => Button::Stop,
        MediaControlEvent::Seek(direction) => Button::SeekStep {
            forward: forward(direction),
        },
        MediaControlEvent::SeekBy(direction, offset) => Button::SeekBy {
            forward: forward(direction),
            offset,
        },
        MediaControlEvent::SetPosition(MediaPosition(position)) => Button::SeekTo(position),
        _ => return None,
    })
}

fn open(
    hwnd: Option<isize>,
    events: smol::channel::Sender<Button>,
) -> Result<MediaControls, souvlaki::Error> {
    let mut controls = MediaControls::new(PlatformConfig {
        display_name: "Noir Player",
        dbus_name: "app.noirplayer.desktop",
        hwnd: hwnd.map(|hwnd| hwnd as *mut std::ffi::c_void),
    })?;
    controls.attach(move |event| {
        if let Some(button) = button(event) {
            let _ = events.try_send(button);
        }
    })?;
    Ok(controls)
}

fn apply(controls: &mut MediaControls, update: Update) -> Result<(), souvlaki::Error> {
    if let Some(Metadata {
        title,
        artist,
        album,
        duration,
        cover_url,
    }) = &update.metadata
    {
        controls.set_metadata(MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album: Some(album),
            duration: *duration,
            cover_url: cover_url.as_deref(),
        })?;
    }
    if let Some(playback) = update.playback {
        let progress = Some(MediaPosition(playback.position));
        controls.set_playback(match playback.status {
            Status::Playing => MediaPlayback::Playing { progress },
            Status::Paused => MediaPlayback::Paused { progress },
            Status::Stopped => MediaPlayback::Stopped,
        })?;
    }
    Ok(())
}

/// Windows loads the cover file synchronously, so everything there runs on a
/// thread of its own, away from the window.
#[cfg(windows)]
pub struct Backend(std::sync::mpsc::Sender<Update>);

#[cfg(windows)]
impl Backend {
    pub fn start(hwnd: Option<isize>, events: smol::channel::Sender<Button>) -> Option<Self> {
        // souvlaki panics without a window.
        let hwnd = hwnd?;
        let (sender, updates) = std::sync::mpsc::channel::<Update>();
        std::thread::Builder::new()
            .name("media-controls".into())
            .spawn(move || {
                let mut controls = match open(Some(hwnd), events) {
                    Ok(controls) => controls,
                    Err(error) => {
                        eprintln!("System media controls are unavailable: {error}");
                        return;
                    }
                };
                for update in updates {
                    if let Err(error) = apply(&mut controls, update) {
                        eprintln!("Could not update the system media controls: {error}");
                    }
                }
            })
            .ok()?;
        Some(Self(sender))
    }

    pub fn send(&mut self, update: Update) {
        let _ = self.0.send(update);
    }
}

/// macOS delivers commands on the main thread and loads artwork on its own.
#[cfg(target_os = "macos")]
pub struct Backend(MediaControls);

#[cfg(target_os = "macos")]
impl Backend {
    pub fn start(hwnd: Option<isize>, events: smol::channel::Sender<Button>) -> Option<Self> {
        match open(hwnd, events) {
            Ok(controls) => Some(Self(controls)),
            Err(error) => {
                eprintln!("System media controls are unavailable: {error}");
                None
            }
        }
    }

    pub fn send(&mut self, update: Update) {
        if let Err(error) = apply(&mut self.0, update) {
            eprintln!("Could not update the system media controls: {error}");
        }
    }
}
