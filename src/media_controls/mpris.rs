//! Linux: the MPRIS D-Bus interface, which desktop environments use for media
//! keys, headset buttons and their media overlay.

use super::types::{Button, Metadata, Status, Update};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, Value};
use zbus::{blocking, interface};

const BUS_NAME: &str = "org.mpris.MediaPlayer2.app.noirplayer.desktop";
/// The basename of the installed `.desktop` file, without its extension.
const DESKTOP_ENTRY: &str = "app.noirplayer.desktop";
const PATH: &str = "/org/mpris/MediaPlayer2";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

struct Root {
    events: smol::channel::Sender<Button>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        let _ = self.events.try_send(Button::Raise);
    }

    fn quit(&self) {
        let _ = self.events.try_send(Button::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "Noir Player"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        DESKTOP_ENTRY
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player {
    events: smol::channel::Sender<Button>,
    metadata: Metadata,
    /// Numbers each song, so `SetPosition` for a previous one is ignored.
    track: u64,
    status: Status,
    /// The position when last published, and when that was. Clients read
    /// `Position` whenever they like, so it is worked out on demand.
    position: Duration,
    since: Instant,
    volume: f64,
}

impl Player {
    fn send(&self, button: Button) {
        let _ = self.events.try_send(button);
    }

    fn track_id(&self) -> String {
        if self.metadata.title.is_empty() {
            NO_TRACK.into()
        } else {
            format!("/app/noirplayer/track/{}", self.track)
        }
    }

    fn position_now(&self) -> i64 {
        let mut position = self.position;
        if self.status == Status::Playing {
            position += self.since.elapsed();
        }
        if let Some(duration) = self.metadata.duration {
            position = position.min(duration);
        }
        micros(position)
    }
}

fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_micros()).unwrap_or(i64::MAX)
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        self.send(Button::Next);
    }

    fn previous(&self) {
        self.send(Button::Previous);
    }

    fn pause(&self) {
        self.send(Button::Pause);
    }

    fn play_pause(&self) {
        self.send(Button::Toggle);
    }

    fn stop(&self) {
        self.send(Button::Stop);
    }

    fn play(&self) {
        self.send(Button::Play);
    }

    fn seek(&self, offset: i64) {
        self.send(Button::SeekBy {
            forward: offset >= 0,
            offset: Duration::from_micros(offset.unsigned_abs()),
        });
    }

    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let Ok(position) = u64::try_from(position) else {
            return;
        };
        let position = Duration::from_micros(position);
        let in_range = self
            .metadata
            .duration
            .is_some_and(|duration| position <= duration);
        if in_range && track_id.as_str() == self.track_id() {
            self.send(Button::SeekTo(position));
        }
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        match self.status {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Stopped",
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'_>> {
        let mut map = HashMap::new();
        let track_id = ObjectPath::try_from(self.track_id()).expect("a valid object path");
        map.insert("mpris:trackid".to_owned(), Value::from(track_id));
        let Metadata {
            title,
            artist,
            album,
            duration,
            cover_url,
        } = &self.metadata;
        if title.is_empty() {
            return map;
        }
        map.insert("xesam:title".to_owned(), Value::from(title.as_str()));
        map.insert(
            "xesam:artist".to_owned(),
            Value::from(vec![artist.as_str()]),
        );
        map.insert("xesam:album".to_owned(), Value::from(album.as_str()));
        if let Some(duration) = duration {
            map.insert("mpris:length".to_owned(), Value::from(micros(*duration)));
        }
        if let Some(url) = cover_url {
            map.insert("mpris:artUrl".to_owned(), Value::from(url.as_str()));
        }
        map
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.position_now()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.volume
    }

    #[zbus(property)]
    fn set_volume(&mut self, volume: f64) {
        self.send(Button::Volume(volume));
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub struct Backend(mpsc::Sender<Update>);

impl Backend {
    /// Connects on a thread of its own. Without a session bus the thread logs
    /// why and ends, and updates are dropped.
    pub fn start(_hwnd: Option<isize>, events: smol::channel::Sender<Button>) -> Option<Self> {
        let (sender, updates) = mpsc::channel();
        std::thread::Builder::new()
            .name("mpris".into())
            .spawn(move || {
                if let Err(error) = serve(events, updates) {
                    eprintln!("System media controls are unavailable: {error}");
                }
            })
            .ok()?;
        Some(Self(sender))
    }

    pub fn send(&mut self, update: Update) {
        let _ = self.0.send(update);
    }
}

fn serve(
    events: smol::channel::Sender<Button>,
    updates: mpsc::Receiver<Update>,
) -> zbus::Result<()> {
    let player = Player {
        events: events.clone(),
        metadata: Metadata::default(),
        track: 0,
        status: Status::Stopped,
        position: Duration::ZERO,
        since: Instant::now(),
        volume: 1.0,
    };
    // The name is claimed once the objects are served, so a client that sees it
    // can call straight away.
    let connection = blocking::connection::Builder::session()?
        .serve_at(PATH, Root { events })?
        .serve_at(PATH, player)?
        .name(BUS_NAME)?
        .build()?;
    let interface = connection.object_server().interface::<_, Player>(PATH)?;
    for update in updates {
        let emitter = interface.signal_emitter();
        let mut player = interface.get_mut();
        if let Some(metadata) = update.metadata {
            // A cover arriving late does not make it another song.
            let same_song = player.metadata.title == metadata.title
                && player.metadata.artist == metadata.artist
                && player.metadata.album == metadata.album;
            if !same_song {
                player.track += 1;
            }
            player.metadata = metadata;
            zbus::block_on(player.metadata_changed(emitter))?;
        }
        if let Some(playback) = update.playback {
            player.position = playback.position;
            player.since = Instant::now();
            if player.status != playback.status {
                player.status = playback.status;
                zbus::block_on(player.playback_status_changed(emitter))?;
            }
            if playback.seeked {
                zbus::block_on(Player::seeked(emitter, micros(playback.position)))?;
            }
        }
        if let Some(volume) = update.volume {
            player.volume = volume;
            zbus::block_on(player.volume_changed(emitter))?;
        }
    }
    Ok(())
}
