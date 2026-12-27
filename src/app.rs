use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::discover_job::DiscoverJobs;
use crate::library_cache::LibraryCache;
use crate::media::{self, MediaPlayer, Track};
use crate::views::{discover, library, player, playlists};
use crate::widgets::{player_bar, queue_panel, sidebar};

#[path = "store.rs"]
pub mod store;

use store::{RepeatMode, Store};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActiveTab {
    Library,
    Player,
    Playlists,
    Discover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Seek,
    Volume,
}

/// What is on screen that Escape might dismiss, in priority order.
#[derive(Clone, Copy, Debug, Default)]
struct EscapeContext {
    song_menu: bool,
    update_dialog: bool,
    /// An update is downloading, verifying or installing.
    update_busy: bool,
    equalizer: bool,
    settings: bool,
    /// The Library filter or sort menu, when nothing is drawn over it.
    library_menu: bool,
    on_player: bool,
    typing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum EscapeAction {
    CloseSongMenu,
    CloseUpdateDialog,
    /// Escape is swallowed: a running download is only stopped with Cancel,
    /// never dismissed silently.
    KeepUpdateDialog,
    CloseEqualizer,
    CloseSettings,
    CloseLibraryMenu,
    LeavePlayer,
    Nothing,
}

fn escape_action(state: EscapeContext) -> EscapeAction {
    if state.song_menu {
        EscapeAction::CloseSongMenu
    } else if state.update_dialog && state.update_busy {
        EscapeAction::KeepUpdateDialog
    } else if state.update_dialog {
        EscapeAction::CloseUpdateDialog
    } else if state.equalizer {
        EscapeAction::CloseEqualizer
    } else if state.settings {
        EscapeAction::CloseSettings
    } else if state.library_menu {
        EscapeAction::CloseLibraryMenu
    } else if state.on_player && !state.typing {
        EscapeAction::LeavePlayer
    } else {
        EscapeAction::Nothing
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LibraryTab {
    Music,
    /// The song list on its own, without the greeting and recent shelves.
    AllSongs,
    Favourites,
    Albums,
    Artists,
    Folders,
    RecentlyPlayed,
}

/// Ordering applied to every song list in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    TitleAsc,
    TitleDesc,
    Artist,
    Album,
    Duration,
    RecentlyAdded,
    RecentlyPlayed,
}

impl SortMode {
    pub const ALL: [SortMode; 7] = [
        SortMode::TitleAsc,
        SortMode::TitleDesc,
        SortMode::Artist,
        SortMode::Album,
        SortMode::RecentlyAdded,
        SortMode::Duration,
        SortMode::RecentlyPlayed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::TitleAsc => "Title (A\u{2013}Z)",
            SortMode::TitleDesc => "Title (Z\u{2013}A)",
            SortMode::Artist => "Artist",
            SortMode::Album => "Album",
            SortMode::Duration => "Duration",
            SortMode::RecentlyAdded => "Date Added",
            SortMode::RecentlyPlayed => "Recently Played",
        }
    }

    /// Only the alphabetical orderings are broken into letter sections.
    pub fn has_letter_sections(self) -> bool {
        matches!(self, SortMode::TitleAsc | SortMode::TitleDesc)
    }
}

/// Each music folder with its song count.
type FolderCounts = std::rc::Rc<[(PathBuf, usize)]>;

fn sort_tracks(
    mode: SortMode,
    tracks: &[Track],
    history: &[PathBuf],
    mut indices: Vec<usize>,
) -> Vec<usize> {
    let title_key = |index: &usize| -> (u8, char, String, String) {
        let track = &tracks[*index];
        let letter = section_letter(&track.title);
        (
            u8::from(letter != '#'),
            letter,
            track.title.to_lowercase(),
            track.artist.to_lowercase(),
        )
    };
    indices.retain(|&index| index < tracks.len());
    match mode {
        SortMode::TitleAsc => indices.sort_by_cached_key(title_key),
        SortMode::TitleDesc => {
            indices.sort_by_cached_key(title_key);
            indices.reverse();
        }
        SortMode::Artist => indices.sort_by_cached_key(|&index| {
            let track = &tracks[index];
            (
                track.artist.to_lowercase(),
                track.album.to_lowercase(),
                track.title.to_lowercase(),
            )
        }),
        SortMode::Album => indices.sort_by_cached_key(|&index| {
            let track = &tracks[index];
            (
                track.album.to_lowercase(),
                track.title.to_lowercase(),
                track.artist.to_lowercase(),
            )
        }),
        SortMode::Duration => indices.sort_by_cached_key(|&index| {
            let track = &tracks[index];
            (track.duration, track.title.to_lowercase())
        }),
        SortMode::RecentlyAdded => indices.sort_by_cached_key(|&index| {
            let track = &tracks[index];
            // Newest first; files without a timestamp sort last.
            (std::cmp::Reverse(track.added), track.title.to_lowercase())
        }),
        SortMode::RecentlyPlayed => {
            // `history` is newest first; songs not in it follow by title.
            let ranks: std::collections::HashMap<&std::path::Path, usize> = history
                .iter()
                .enumerate()
                .map(|(rank, path)| (path.as_path(), rank))
                .collect();
            indices.sort_by_cached_key(|index| {
                let rank = ranks.get(tracks[*index].path.as_path());
                (rank.copied().unwrap_or(usize::MAX), title_key(index))
            });
        }
    }
    indices
}

/// How many of `paths` lie under each of `folders`, in the folders' order.
fn count_by_folder<'a>(
    folders: Vec<PathBuf>,
    paths: impl Iterator<Item = &'a std::path::Path>,
) -> Vec<(PathBuf, usize)> {
    let mut counts: Vec<_> = folders.into_iter().map(|folder| (folder, 0)).collect();
    for path in paths {
        for (folder, count) in &mut counts {
            if path.starts_with(folder) {
                *count += 1;
            }
        }
    }
    counts
}

/// A short note for each folder whose name another folder shares, telling them
/// apart: the nearest parent that differs, which for twin trees is the drive.
/// Folders with a name of their own get none.
pub fn folder_hints(folders: &[PathBuf]) -> Vec<Option<String>> {
    // Split by hand so that both separators work on every system.
    let parts: Vec<Vec<String>> = folders
        .iter()
        .map(|folder| {
            folder
                .to_string_lossy()
                .split(['/', '\\'])
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect()
        })
        .collect();
    parts
        .iter()
        .enumerate()
        .map(|(index, own)| {
            let (name, parents) = own.split_last()?;
            let twins: Vec<&[String]> = parts
                .iter()
                .enumerate()
                .filter(|&(other, twin)| other != index && twin.last() == Some(name))
                .map(|(_, twin)| &twin[..twin.len() - 1])
                .collect();
            if twins.is_empty() {
                return None;
            }
            let single = (1..=parents.len()).find_map(|depth| {
                let part = &parents[parents.len() - depth];
                twins
                    .iter()
                    .all(|twin| twin.iter().rev().nth(depth - 1) != Some(part))
                    .then(|| part.clone())
            });
            // No one parent is enough: take as much of the path as it needs.
            let chain = || {
                (1..=parents.len())
                    .map(|depth| &parents[parents.len() - depth..])
                    .find(|tail| twins.iter().all(|twin| !twin.ends_with(tail)))
                    .unwrap_or(parents)
                    .join("/")
            };
            Some(single.unwrap_or_else(chain)).filter(|hint| !hint.is_empty())
        })
        .collect()
}

/// The letter a song is filed under. Titles that do not start with a Latin
/// letter (numbers, symbols, other scripts) share the leading `#` section.
pub fn section_letter(title: &str) -> char {
    match title.trim_start().chars().next() {
        Some(letter) if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
        _ => '#',
    }
}

/// A destination in the left navigation rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDestination {
    Library,
    Favourites,
    Albums,
    Artists,
    Folders,
    Playlists,
    Discover,
    RecentlyPlayed,
}

impl NavDestination {
    pub fn label(self) -> &'static str {
        match self {
            NavDestination::Library => "Library",
            NavDestination::Favourites => "Favorites",
            NavDestination::Albums => "Albums",
            NavDestination::Artists => "Artists",
            NavDestination::Folders => "Folders",
            NavDestination::Playlists => "Playlists",
            NavDestination::Discover => "Discover",
            NavDestination::RecentlyPlayed => "Recently Played",
        }
    }

    /// The library tab a destination selects, if it is a library view.
    fn library_tab(self) -> Option<LibraryTab> {
        match self {
            NavDestination::Library => Some(LibraryTab::Music),
            NavDestination::Favourites => Some(LibraryTab::Favourites),
            NavDestination::Albums => Some(LibraryTab::Albums),
            NavDestination::Artists => Some(LibraryTab::Artists),
            NavDestination::Folders => Some(LibraryTab::Folders),
            NavDestination::RecentlyPlayed => Some(LibraryTab::RecentlyPlayed),
            NavDestination::Playlists | NavDestination::Discover => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Collection {
    Album(String),
    Artist(String),
    Playlist(String),
    Folder(PathBuf),
}

impl Collection {
    pub fn name(&self) -> &str {
        match self {
            Self::Album(name) | Self::Artist(name) | Self::Playlist(name) => name,
            Self::Folder(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Folder"),
        }
    }
}

/// The song an action sheet is open for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongMenu {
    pub index: usize,
    /// Set when the sheet was opened from a playlist, which adds a remove action.
    pub playlist: Option<String>,
}

/// A running update download. Dropping it cancels the transfer.
struct UpdateJob {
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    received: std::sync::Arc<std::sync::atomic::AtomicU64>,
    total: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Drop for UpdateJob {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// How long the volume readout stays up after the last change, and so also how
/// long the volume waits to be written.
const VOLUME_HUD_DURATION: Duration = Duration::from_millis(1500);

/// Which Discover service a key in Settings belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiKeyField {
    LastFm,
}

pub struct NoirPlayerModel {
    pub active_tab: ActiveTab,
    pub library_tab: LibraryTab,
    pub library_search: Entity<InputState>,
    pub library_detail: Option<Collection>,
    pub selected_folder_filter: Option<PathBuf>,
    pub playlist_detail: Option<String>,
    pub tracks: Vec<Track>,
    pub albums: Vec<(String, Vec<usize>)>,
    pub artists: Vec<(String, Vec<usize>)>,
    pub store: Store,
    /// O(1) favourite lookup for the song list. Rebuilt whenever the store
    /// is replaced; the serialized `Vec` stays the source of truth.
    favourites_set: std::collections::HashSet<PathBuf>,
    /// Bumped whenever the library or the saved store is replaced, so data
    /// derived from them can be cached and invalidated cheaply.
    data_generation: u64,
    /// Bumped only when the library itself is replaced; background cover
    /// loading is abandoned when it moves.
    library_generation: u64,
    /// The playlist page's unavailable files, keyed on `data_generation` and
    /// the playlist name, so renders (every playback tick) just read it.
    playlist_missing_cache: Option<(u64, String, std::rc::Rc<[PathBuf]>)>,
    /// The filter menu's folder counts, keyed on `data_generation`.
    folder_counts_cache: Option<(u64, FolderCounts)>,
    /// Covers belonging to a library that has been replaced, waiting for a frame
    /// to release their renderer textures on. Those outlive the images
    /// themselves and only go away when the window is told, and the library is
    /// replaced from a background task that has no window to tell.
    retired_covers: Vec<std::sync::Arc<RenderImage>>,
    /// The now-playing cover at hero resolution, and the track it belongs to.
    /// Exactly one is kept: the renderer holds every image it has drawn until it
    /// is told to drop it, so caching one per track would grow resident memory
    /// by a few hundred kilobytes for every song played.
    hero_cover: Option<(PathBuf, std::sync::Arc<RenderImage>)>,
    store_path: Option<PathBuf>,
    pub storage_error: Option<String>,
    pub error: Option<String>,
    pub current: Option<usize>,
    pub queue: Vec<usize>,
    pub is_playing: bool,
    pub player: MediaPlayer,
    /// Headset buttons, media keys and the system overlay; `None` where the
    /// system offers none.
    pub media_controls: Option<crate::media_controls::MediaSession>,
    pub status: SharedString,
    pub scanning: bool,
    pub volume: f32,
    pub discover_search: Entity<InputState>,
    pub discover_tracks: Vec<crate::api::Track>,
    pub discover_loading: bool,
    pub discover_error: Option<String>,
    pub discover_request: u64,
    /// Stops the previous search's yt-dlp runs once a newer search starts.
    discover_search_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The search the Discover list was last loaded for; empty for Trending.
    discover_query: String,
    /// The theme the title bar was last tinted for; `None` until first drawn.
    titlebar_light: Option<bool>,
    pub discover_audio_status: Option<String>,
    pub discover_audio_error: Option<String>,
    pub discover_jobs: DiscoverJobs,
    discover_cached: Vec<media::PreparedAudio>,
    discover_downloads: Vec<Track>,
    /// Thumbnails for the listed Discover songs.
    pub discover_art: crate::discover_art::DiscoverArt,
    pub song_menu: Option<SongMenu>,
    /// Resuming happens once, after the first scan finds the library.
    resume_attempted: bool,
    pub sort_mode: SortMode,
    pub sort_menu_open: bool,
    pub media_menu_open: bool,
    pub queue_open: bool,
    pub lyrics_open: bool,
    pub lyrics: crate::views::lyrics::LyricsPanel,
    /// The "search again" box of the lyrics panel.
    pub lyrics_search: Entity<InputState>,
    /// Laid-out bounds of the player bar scrubber, used to map clicks to a time.
    pub seek_bounds: Option<Bounds<Pixels>>,
    /// Laid-out bounds of the volume slider track.
    pub volume_bounds: Option<Bounds<Pixels>>,
    pub slider_drag: Option<SliderKind>,
    /// Scrub position shown while the seek bar is dragged; the seek happens on release.
    pub seek_preview: Option<f32>,
    pub settings_open: bool,
    pub equalizer_open: bool,
    pub root_focus_handle: FocusHandle,
    pub settings_focus_handle: FocusHandle,
    pub equalizer_focus_handle: FocusHandle,
    pub settings_category: crate::views::settings::SettingsCategory,
    pub settings_search: Entity<InputState>,
    /// The Last.fm key input in Settings. Empty means Discover goes through
    /// Noir Player's server.
    pub lastfm_key_input: Entity<InputState>,
    /// The key has been edited but not written yet. Keys are written once the
    /// field is left rather than on every keystroke.
    api_keys_dirty: bool,
    pub settings_selected_index: usize,
    pub volume_hud_until: Option<std::time::Instant>,
    /// Whether a task is already waiting for the volume to stop changing. A
    /// held arrow key arrives at the key-repeat rate, and every one of those
    /// used to spawn its own timer and write the whole store to disk.
    volume_settling: bool,
    pub update_status: crate::update::UpdateStatus,
    pub update_dialog_open: bool,
    /// Held by the update dialog while it is open, so its own Escape handler
    /// runs even when it opened over Settings.
    pub update_focus_handle: FocusHandle,
    pub install_notice_focus_handle: FocusHandle,
    /// Left by an update helper that could not finish, shown once.
    pub install_notice: Option<String>,
    pub latest_release: Option<crate::update::ReleaseInfo>,
    update_job: Option<UpdateJob>,
    _subscriptions: Vec<Subscription>,
    dialog_subscription: Option<Subscription>,
}

/// The saved store as read once at startup, handed to the window so it is not
/// read and parsed a second time.
pub struct LoadedStore {
    store: Store,
    path: Option<PathBuf>,
    error: Option<String>,
}

impl LoadedStore {
    pub fn load() -> Self {
        match Store::default_path() {
            Ok(path) => match Store::load(&path) {
                Ok(store) => Self {
                    store,
                    path: Some(path),
                    error: None,
                },
                Err(error) => Self {
                    store: Store::default(),
                    path: None,
                    error: Some(format!("{error:#}. Saved data was not changed.")),
                },
            },
            Err(error) => Self {
                store: Store::default(),
                path: None,
                error: Some(format!("{error:#}")),
            },
        }
    }

    pub fn theme_mode(&self) -> &str {
        &self.store.theme_mode
    }
}

/// How many covers are read and built per batch. Small enough that the first
/// ones (the top of the list) appear almost at once.
const COVER_BATCH: usize = 24;

impl NoirPlayerModel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, loaded: LoadedStore) -> Self {
        let player = MediaPlayer::new();
        let LoadedStore {
            store,
            path: store_path,
            error: storage_error,
        } = loaded;
        let library_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search title, artist or album"));
        let discover_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search tracks (Enter)"));
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Select an option..."));
        let lyrics_search = cx.new(|cx| InputState::new(window, cx).placeholder("Artist - Title"));
        let lastfm_key_input = Self::api_key_input(&store.lastfm_api_key, window, cx);
        let subscriptions = vec![
            cx.subscribe(&lyrics_search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.search_lyrics(cx);
                }
            }),
            cx.subscribe(&lastfm_key_input, |this, input, event: &InputEvent, cx| {
                this.api_key_event(ApiKeyField::LastFm, &input, event, cx)
            }),
            cx.subscribe(&library_search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&discover_search, |this, input, event: &InputEvent, cx| {
                match event {
                    InputEvent::PressEnter { .. } => {
                        this.load_discover(input.read(cx).value().to_string(), cx);
                    }
                    // Clearing the box (its ✕ or deleting the text) goes back
                    // to Trending, as when Discover first opens.
                    InputEvent::Change
                        if input.read(cx).value().trim().is_empty()
                            && !this.discover_query.is_empty() =>
                    {
                        this.load_discover(String::new(), cx);
                    }
                    _ => {}
                }
            }),
            cx.subscribe(&settings_search, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        let volume = store.volume;
        let favourites_set = store.favourites.iter().cloned().collect();
        player.set_volume(volume);
        player.set_equalizer_enabled(store.equalizer_enabled);
        player.set_equalizer_gains(store.equalizer_gains);
        cx.spawn(async move |this, cx| loop {
            smol::Timer::after(Duration::from_millis(250)).await;
            if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                break;
            }
        })
        .detach();
        let mut model = Self {
            active_tab: ActiveTab::Library,
            library_tab: LibraryTab::Music,
            library_search,
            library_detail: None,
            selected_folder_filter: None,
            playlist_detail: None,
            tracks: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            store,
            favourites_set,
            retired_covers: Vec::new(),
            hero_cover: None,
            store_path,
            storage_error,
            error: None,
            current: None,
            queue: Vec::new(),
            is_playing: false,
            player,
            media_controls: crate::media_controls::start(window, cx),
            status: "Loading library...".into(),
            scanning: false,
            volume,
            volume_hud_until: None,
            volume_settling: false,
            discover_search,
            discover_tracks: Vec::new(),
            discover_loading: false,
            discover_error: None,
            discover_request: 0,
            discover_search_cancel: Default::default(),
            discover_query: String::new(),
            titlebar_light: None,
            discover_audio_status: None,
            discover_audio_error: None,
            discover_jobs: Default::default(),
            discover_cached: Vec::new(),
            discover_downloads: Vec::new(),
            discover_art: Default::default(),
            song_menu: None,
            resume_attempted: false,
            data_generation: 0,
            library_generation: 0,
            playlist_missing_cache: None,
            folder_counts_cache: None,
            sort_mode: SortMode::TitleAsc,
            sort_menu_open: false,
            media_menu_open: false,
            queue_open: true,
            lyrics_open: false,
            lyrics: crate::views::lyrics::LyricsPanel::new(),
            lyrics_search,
            seek_bounds: None,
            volume_bounds: None,
            slider_drag: None,
            seek_preview: None,
            settings_open: false,
            equalizer_open: false,
            root_focus_handle: cx.focus_handle(),
            settings_focus_handle: cx.focus_handle(),
            equalizer_focus_handle: cx.focus_handle(),
            settings_category: crate::views::settings::SettingsCategory::All,
            settings_search,
            lastfm_key_input,
            api_keys_dirty: false,
            settings_selected_index: 0,
            update_status: crate::update::UpdateStatus::Idle,
            update_dialog_open: false,
            update_focus_handle: cx.focus_handle(),
            install_notice_focus_handle: cx.focus_handle(),
            install_notice: crate::update::take_install_notice(),
            latest_release: None,
            update_job: None,
            _subscriptions: subscriptions,
            dialog_subscription: None,
        };
        if model.store.auto_check_updates {
            cx.spawn(async move |this, cx| {
                smol::Timer::after(Duration::from_secs(3)).await;
                let _ = this.update(cx, |this, cx| {
                    this.check_for_updates(false, cx);
                });
            })
            .detach();
        }
        // Reclaim previews from a session that was killed before it could.
        cx.background_executor()
            .spawn(async { crate::media::sweep_discover_cache() })
            .detach();
        model.rescan(cx);
        model
    }

    pub fn load_discover(&mut self, query: String, cx: &mut Context<Self>) {
        self.discover_request = self.discover_request.wrapping_add(1);
        let request = self.discover_request;
        self.discover_loading = true;
        self.discover_error = None;
        self.discover_tracks.clear();
        self.discover_art.hold();
        let query = query.trim().to_owned();
        self.discover_query = query.clone();
        let keys = crate::config::ApiKeys::from_store(&self.store);
        self.discover_search_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.discover_search_cancel = cancel.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if query.is_empty() {
                        crate::api::fetch_trending(&keys)
                    } else {
                        crate::api::search_ranked(&keys, &query, &cancel)
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.discover_request != request {
                    return;
                }
                this.discover_loading = false;
                match result {
                    Ok(tracks) => this.discover_tracks = tracks,
                    Err(error) => this.discover_error = Some(error.to_string()),
                }
                this.discover_art.show(&this.discover_tracks);
                this.start_discover_art(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Starts thumbnail downloads for listed songs while a slot is free; each
    /// one that finishes starts the next.
    fn start_discover_art(&mut self, cx: &mut Context<Self>) {
        while let Some((key, track)) = self.discover_art.next_download() {
            cx.spawn(async move |this, cx| {
                let outcome = cx
                    .background_executor()
                    .spawn(async move { load_discover_art(&track) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.discover_art.finish(&key, outcome);
                    this.start_discover_art(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn discover_audio_busy(&self) -> bool {
        self.discover_jobs.current().is_some()
    }

    /// Asks GitHub for a newer release. A `manual` check comes from Check Now
    /// and reports failures; the automatic check at launch only logs them and
    /// puts the status back, so a flaky network never greets the user with an
    /// error.
    pub fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_status == crate::update::UpdateStatus::Checking {
            return;
        }
        let previous = std::mem::replace(
            &mut self.update_status,
            crate::update::UpdateStatus::Checking,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::update::check_latest_release(Duration::from_secs(10)) })
                .await;

            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Some(release)) => {
                        this.latest_release = Some(release.clone());
                        this.update_status = crate::update::UpdateStatus::Available(release);
                        this.update_dialog_open = true;
                        // Works out how this copy was installed while the
                        // user reads the notes, rather than on the UI thread
                        // when they choose to download.
                        #[cfg(target_os = "linux")]
                        cx.background_executor()
                            .spawn(async { crate::update::installs_in_place() })
                            .detach();
                    }
                    Ok(None) => {
                        this.update_status = crate::update::UpdateStatus::UpToDate;
                    }
                    Err(error) if manual => {
                        this.update_status = crate::update::UpdateStatus::Error(error.to_string());
                    }
                    Err(error) => {
                        eprintln!("Automatic update check failed: {error:#}");
                        this.update_status = previous;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Downloads the installer for the available release and verifies it
    /// against the checksum published with the release.
    pub fn start_update_download(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::sync::Arc;

        if self.update_job.is_some() {
            return;
        }
        let Some(release) = self.latest_release.clone() else {
            return;
        };
        let Some(asset) = release
            .platform_asset(self.store.update_install_type)
            .cloned()
        else {
            self.update_status = crate::update::UpdateStatus::Error(format!(
                "Release {} has no installer for this platform.",
                release.tag_name
            ));
            cx.notify();
            return;
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let received = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(asset.size));
        self.update_job = Some(UpdateJob {
            cancel: cancel.clone(),
            received: received.clone(),
            total: total.clone(),
        });
        self.update_status = crate::update::UpdateStatus::Downloading {
            received: 0,
            total: asset.size,
        };
        self.update_dialog_open = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let asset_name = asset.name.clone();
            let download = cx
                .background_executor()
                .spawn(async move {
                    let dir = crate::update::update_dir()?;
                    crate::update::download_asset(&asset, &dir, &cancel, &|got, size| {
                        received.store(got, Ordering::Relaxed);
                        total.store(size, Ordering::Relaxed);
                    })
                })
                .await;

            let path = match download {
                Ok(path) => path,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.finish_update_job(Err(format!("{error:#}")), cx);
                    });
                    return;
                }
            };

            let _ = this.update(cx, |this, cx| {
                this.update_status = crate::update::UpdateStatus::Verifying;
                cx.notify();
            });

            let verify_path = path.clone();
            let verified = cx
                .background_executor()
                .spawn(async move {
                    let expected = crate::update::expected_checksum(
                        &release,
                        &asset_name,
                        Duration::from_secs(30),
                    )?;
                    let Some(expected) = expected else {
                        anyhow::bail!(
                            "This release publishes no checksum, so the download cannot be verified."
                        );
                    };
                    let actual = crate::update::sha256_file(&verify_path)?;
                    if !actual.eq_ignore_ascii_case(&expected) {
                        let _ = std::fs::remove_file(&verify_path);
                        anyhow::bail!("The download did not match its checksum and was deleted.");
                    }
                    Ok(())
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.finish_update_job(
                    verified.map(|()| path).map_err(|error| format!("{error:#}")),
                    cx,
                );
            });
        })
        .detach();
    }

    fn finish_update_job(&mut self, result: Result<PathBuf, String>, cx: &mut Context<Self>) {
        self.update_job = None;
        self.update_status = match result {
            Ok(path) => crate::update::UpdateStatus::Ready(path),
            Err(error) => crate::update::UpdateStatus::Error(error),
        };
        cx.notify();
    }

    pub fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        if self.update_job.take().is_none() {
            return;
        }
        self.update_status = match self.latest_release.clone() {
            Some(release) => crate::update::UpdateStatus::Available(release),
            None => crate::update::UpdateStatus::Idle,
        };
        cx.notify();
    }

    /// Saves how Windows updates install, from Settings. Only an all-users
    /// copy offers the choice; updating for all users is an explicit opt-in.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn choose_install_type(
        &mut self,
        choice: crate::app::store::InstallPreference,
        cx: &mut Context<Self>,
    ) {
        if self.store.update_install_type != Some(choice) {
            self.store.update_install_type = Some(choice);
            self.save_current_store(cx);
            // A downloaded installer may be the other kind; fetch the one that
            // matches the new choice instead.
            if let (crate::update::UpdateStatus::Ready(_), Some(release)) =
                (&self.update_status, self.latest_release.clone())
            {
                self.update_status = crate::update::UpdateStatus::Available(release);
            }
        }
        cx.notify();
    }

    pub fn dismiss_install_notice(&mut self, cx: &mut Context<Self>) {
        self.install_notice = None;
        cx.notify();
    }

    /// Hands the verified installer to the platform and quits, so it can
    /// replace files this process is holding open. On Linux the package
    /// manager waits on a password prompt, so the installer is started off
    /// the UI thread.
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        let crate::update::UpdateStatus::Ready(path) = self.update_status.clone() else {
            return;
        };
        self.update_status = crate::update::UpdateStatus::Installing;
        let preference = self.store.update_install_type;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::update::launch_installer(&path, preference) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(crate::update::InstallOutcome::Quit) => {
                    this.is_playing = false;
                    this.player.stop();
                    cx.quit();
                }
                Ok(crate::update::InstallOutcome::Stay(message)) => {
                    this.update_status = crate::update::UpdateStatus::Notice(message);
                    this.update_dialog_open = true;
                    cx.notify();
                }
                Err(error) => {
                    this.update_status = crate::update::UpdateStatus::Error(format!("{error:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn cancel_discover_audio(&mut self, cx: &mut Context<Self>) {
        if self.discover_jobs.cancel() {
            self.discover_audio_status = Some("Audio request cancelled.".into());
        }
        cx.notify();
    }

    pub(crate) fn cancel_preparing_audio(&mut self, cx: &mut Context<Self>) {
        if self
            .discover_jobs
            .current()
            .is_some_and(|job| job.preparing)
        {
            self.cancel_discover_audio(cx);
        }
    }

    pub fn discover_audio(
        &mut self,
        source: crate::api::Track,
        download: bool,
        cx: &mut Context<Self>,
    ) {
        if !download {
            if let Some(index) = self.tracks.iter().position(|track| {
                track.title.trim().eq_ignore_ascii_case(source.name.trim())
                    && track
                        .artist
                        .trim()
                        .eq_ignore_ascii_case(source.artist.trim())
            }) {
                self.play_index(index, cx);
                return;
            }
            if !self.player.has_output() {
                self.discover_audio_error =
                    Some("Audio device unavailable. Download is still available.".into());
                cx.notify();
                return;
            }
        }
        self.cancel_discover_audio(cx);
        let (request, cancel, progress) = self.discover_jobs.start(&source, !download);
        self.discover_audio_error = None;
        self.discover_audio_status = Some(if download {
            format!("Downloading {} — {}...", source.name, source.artist)
        } else {
            format!(
                "Preparing audio: {} — {} (cached download, not streaming)...",
                source.name, source.artist
            )
        });
        let cached = self
            .discover_cached
            .iter()
            .find(|cached| {
                cached.track.title == source.name && cached.track.artist == source.artist
            })
            .map(|cached| cached.track.path.clone());
        let download_folder = if download {
            Some(self.effective_download_folder())
        } else {
            None
        };
        let format = self.store.discover_format;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    media::prepare_discover_audio(
                        &source,
                        format,
                        download,
                        cached.as_deref(),
                        download_folder.as_deref(),
                        &cancel,
                        &|message| {
                            if let Ok(mut value) = progress.lock() {
                                *value = message.to_owned();
                            }
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.discover_jobs.finish(request) {
                    return;
                }
                match result {
                    Ok(mut prepared) => {
                        let path = prepared.track.path.clone();
                        let mut tracks = this.tracks.clone();
                        if !tracks.iter().any(|track| track.path == path) {
                            tracks.push(prepared.track.clone());
                        }
                        if download {
                            prepared.keep();
                            this.discover_downloads.push(prepared.track.clone());
                            this.discover_audio_status =
                                Some(format!("Downloaded to {}", path.display()));
                        } else {
                            this.discover_audio_status =
                                Some("Audio prepared. Playing local cached audio.".into());
                            this.discover_cached.push(prepared);
                        }
                        this.set_library(tracks, &[], cx);
                        if !download {
                            if let Some(index) =
                                this.tracks.iter().position(|track| track.path == path)
                            {
                                if this.load_index(index, cx) {
                                    this.queue = vec![index];
                                } else {
                                    this.discover_audio_status = None;
                                    this.discover_audio_error = this.error.clone();
                                }
                            }
                        }
                    }
                    Err(error) => {
                        this.discover_audio_status = None;
                        this.discover_audio_error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        let folders = self.effective_music_folders();
        if folders.is_empty() {
            self.status = "Music folder unavailable".into();
            self.error = Some(
                "Could not locate any configured music folders or the system Music folder".into(),
            );
            cx.notify();
            return;
        }
        self.scanning = true;
        self.status = "Scanning music folders...".into();
        let first_scan = self.tracks.is_empty();
        cx.spawn(async move |this, cx| {
            let background = cx.background_executor().clone();
            let cache_path = LibraryCache::default_path();
            let (cache, shown) = {
                let path = cache_path.clone();
                let folders = folders.clone();
                background
                    .spawn(async move {
                        let cache = path.as_deref().map(LibraryCache::load).unwrap_or_default();
                        let shown = media::cached_library(&cache, &folders);
                        (cache, shown)
                    })
                    .await
            };
            if first_scan && !shown.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    // Never replace a library something else has loaded.
                    if this.tracks.is_empty() {
                        this.set_library(shown, &[], cx);
                    }
                });
            }
            let result = background
                .spawn(async move {
                    let (result, fresh) = media::scan_folders(&folders, &cache);
                    // Only rewrite when something was read, added or removed.
                    if !fresh.same_as(&cache) {
                        if let Some(path) = &cache_path {
                            let _ = fresh.save(path);
                        }
                    }
                    result
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.scanning = false;
                this.set_library(result.tracks, &result.errors, cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub fn set_library(
        &mut self,
        mut tracks: Vec<Track>,
        errors: &[String],
        cx: &mut Context<Self>,
    ) {
        for track in self
            .discover_cached
            .iter()
            .map(|cached| &cached.track)
            .chain(self.discover_downloads.iter())
        {
            if track.path.is_file() && !tracks.iter().any(|entry| entry.path == track.path) {
                tracks.push(track.clone());
            }
        }
        let current_path = self.now_playing().map(|track| track.path.clone());
        let queue_paths: Vec<_> = self
            .queue
            .iter()
            .filter_map(|&index| self.tracks.get(index).map(|track| track.path.clone()))
            .collect();
        let listed = tracks
            .iter()
            .filter(|track| !media::is_discover_preview(&track.path))
            .count();
        self.status = format!("{listed} songs").into();
        if !errors.is_empty() {
            self.error = Some(format!(
                "{} scan error(s): {}",
                errors.len(),
                errors.join("; ")
            ));
        }
        let mut album_groups: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::with_capacity(tracks.len());
        let mut artist_groups: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::with_capacity(tracks.len());
        for (i, track) in tracks.iter().enumerate() {
            if media::is_discover_preview(&track.path) {
                continue;
            }
            album_groups
                .entry(track.album.as_str())
                .or_default()
                .push(i);
            artist_groups
                .entry(track.artist.as_str())
                .or_default()
                .push(i);
        }
        let mut album_map: Vec<(String, Vec<usize>)> = album_groups
            .into_iter()
            .map(|(name, list)| (name.to_owned(), list))
            .collect();
        let mut artist_map: Vec<(String, Vec<usize>)> = artist_groups
            .into_iter()
            .map(|(name, list)| (name.to_owned(), list))
            .collect();
        album_map.sort_by_key(|a| a.0.to_lowercase());
        artist_map.sort_by_key(|a| a.0.to_lowercase());
        // A scan reads no artwork, so a file that has not changed keeps the cover
        // it already has instead of losing it until it is loaded again.
        {
            let old: std::collections::HashMap<&std::path::Path, &Track> = self
                .tracks
                .iter()
                .filter(|track| track.artwork_image.is_some())
                .map(|track| (track.path.as_path(), track))
                .collect();
            for track in tracks.iter_mut() {
                if track.artwork_image.is_some() || track.artwork.is_some() {
                    continue;
                }
                if let Some(previous) = old.get(track.path.as_path()) {
                    if previous.added == track.added {
                        track.artwork = previous.artwork.clone();
                        track.artwork_image = previous.artwork_image.clone();
                    }
                }
            }
        }
        self.retire_covers(&tracks);
        self.tracks = tracks;
        self.data_generation = self.data_generation.wrapping_add(1);
        self.library_generation = self.library_generation.wrapping_add(1);
        self.albums = album_map;
        self.artists = artist_map;
        self.queue = store::resolve_paths(&queue_paths, &self.tracks);
        self.current =
            current_path.and_then(|path| self.tracks.iter().position(|track| track.path == path));
        if self.current.is_none() {
            self.cancel_seek_drag();
            self.is_playing = false;
            self.player.stop();
        }
        self.resume_last_song(cx);
        self.load_covers(cx);
        cx.notify();
    }

    /// Reads covers for the tracks that lack one, in the background and in list
    /// order, so the list appears at once and the pictures follow. Abandoned if
    /// the library is replaced meanwhile; its results would be stale.
    fn load_covers(&mut self, cx: &mut Context<Self>) {
        let generation = self.library_generation;
        let wanted: Vec<(usize, PathBuf)> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| {
                track.artwork.is_none()
                    && track.artwork_image.is_none()
                    && !media::is_discover_preview(&track.path)
            })
            .map(|(index, track)| (index, track.path.clone()))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let (sender, receiver) = smol::channel::unbounded();
        cx.background_executor()
            .spawn(async move {
                let mut loader = media::CoverLoader::default();
                for chunk in wanted.chunks(COVER_BATCH) {
                    let paths: Vec<PathBuf> = chunk.iter().map(|(_, path)| path.clone()).collect();
                    let batch: Vec<(usize, media::BuiltCover)> = chunk
                        .iter()
                        .zip(loader.load(&paths))
                        .filter_map(|((index, _), cover)| Some((*index, cover?)))
                        .collect();
                    // A closed receiver means the library moved on.
                    if sender.send(batch).await.is_err() {
                        break;
                    }
                }
            })
            .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(batch) = receiver.recv().await {
                let keep_going = this.update(cx, |this, cx| {
                    if this.library_generation != generation {
                        return false;
                    }
                    for (index, (image, hero)) in batch {
                        if let Some(track) = this.tracks.get_mut(index) {
                            track.artwork = Some(hero);
                            track.artwork_image = Some(image);
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn collection_indices(&self, collection: &Collection) -> Vec<usize> {
        match collection {
            Collection::Album(name) => self
                .albums
                .iter()
                .find(|(album, _)| album == name)
                .map(|(_, indices)| indices.clone())
                .unwrap_or_default(),
            Collection::Artist(name) => self
                .artists
                .iter()
                .find(|(artist, _)| artist == name)
                .map(|(_, indices)| indices.clone())
                .unwrap_or_default(),
            Collection::Playlist(name) => self
                .store
                .playlists
                .iter()
                .find(|playlist| &playlist.name == name)
                .map(|playlist| store::resolve_paths(&playlist.paths, &self.tracks))
                .unwrap_or_default(),
            Collection::Folder(path) => self
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.path.starts_with(path))
                .map(|(index, _)| index)
                .collect(),
        }
    }

    /// The saved paths of playlist `name` that are not in the library, in
    /// playlist order. Cached until the library or the store changes.
    pub fn playlist_missing(&mut self, name: &str) -> std::rc::Rc<[PathBuf]> {
        if let Some((generation, cached_name, missing)) = &self.playlist_missing_cache {
            if *generation == self.data_generation && cached_name == name {
                return missing.clone();
            }
        }
        let library: std::collections::HashSet<&std::path::Path> = self
            .tracks
            .iter()
            .map(|track| track.path.as_path())
            .collect();
        let missing: std::rc::Rc<[PathBuf]> = self
            .store
            .playlists
            .iter()
            .find(|playlist| playlist.name == name)
            .into_iter()
            .flat_map(|playlist| &playlist.paths)
            .filter(|path| !library.contains(path.as_path()))
            .cloned()
            .collect();
        self.playlist_missing_cache =
            Some((self.data_generation, name.to_string(), missing.clone()));
        missing
    }

    pub fn filtered_indices(&self, indices: Vec<usize>, cx: &App) -> Vec<usize> {
        // Lowercase + split the query once; each track tests its precomputed
        // `search_key` with zero allocations.
        let words = store::split_query(&self.library_search.read(cx).value());
        if words.is_empty() {
            return indices
                .into_iter()
                .filter(|&index| index < self.tracks.len())
                .collect();
        }
        indices
            .into_iter()
            .filter(|&index| {
                self.tracks
                    .get(index)
                    .is_some_and(|track| store::matches_search_key(&track.search_key, &words))
            })
            .collect()
    }

    /// Applies the active sort order to `indices`.
    pub fn sorted_indices(&self, indices: Vec<usize>) -> Vec<usize> {
        sort_tracks(
            self.sort_mode,
            &self.tracks,
            &self.store.recently_played,
            indices,
        )
    }

    /// Each music folder with the number of library songs under it. Counted
    /// once per change to the library or the saved folders.
    pub fn folder_counts(&mut self) -> FolderCounts {
        if let Some((generation, counts)) = &self.folder_counts_cache {
            if *generation == self.data_generation {
                return counts.clone();
            }
        }
        let paths = self
            .tracks
            .iter()
            .map(|track| track.path.as_path())
            .filter(|path| !media::is_discover_preview(path));
        let counts: FolderCounts = count_by_folder(self.effective_music_folders(), paths).into();
        self.folder_counts_cache = Some((self.data_generation, counts.clone()));
        counts
    }

    /// Splits sorted `indices` into the sections drawn in the song list. In an
    /// alphabetical order every section carries its letter heading; other
    /// orders return a single unlabelled section.
    #[allow(dead_code)]
    pub fn letter_sections(&self, indices: Vec<usize>) -> Vec<(Option<char>, Vec<usize>)> {
        self.letter_sections_slice(&indices)
    }

    /// Slice version: no ownership juggling for callers that share one queue
    /// across many rows.
    pub fn letter_sections_slice(&self, indices: &[usize]) -> Vec<(Option<char>, Vec<usize>)> {
        if !self.sort_mode.has_letter_sections() {
            return if indices.is_empty() {
                Vec::new()
            } else {
                vec![(None, indices.to_vec())]
            };
        }
        let mut sections: Vec<(Option<char>, Vec<usize>)> = Vec::new();
        for &index in indices {
            let letter = section_letter(&self.tracks[index].title);
            match sections.last_mut() {
                Some((Some(current), songs)) if *current == letter => songs.push(index),
                _ => sections.push((Some(letter), vec![index])),
            }
        }
        sections
    }

    /// Forgets the play history. Only the list is dropped; the songs and
    /// everything else saved alongside them are untouched.
    pub fn clear_recently_played(&mut self, cx: &mut Context<Self>) {
        if self.store.recently_played.is_empty() {
            return;
        }
        let mut next = self.store.clone();
        next.recently_played.clear();
        self.save_store(next, cx);
        cx.notify();
    }

    /// Library indices of the songs played most recently, newest first.
    pub fn recently_played_indices(&self) -> Vec<usize> {
        store::resolve_paths(&self.store.recently_played, &self.tracks)
    }

    /// Indices of the songs that belong to the library. Discover previews
    /// share `tracks` so they can be played, but are never listed.
    pub fn library_indices(&self) -> Vec<usize> {
        (0..self.tracks.len())
            .filter(|&index| !media::is_discover_preview(&self.tracks[index].path))
            .collect()
    }

    /// How many songs the library lists.
    pub fn library_len(&self) -> usize {
        self.tracks
            .iter()
            .filter(|track| !media::is_discover_preview(&track.path))
            .count()
    }

    /// The indices backing the selected sidebar destination, before the search
    /// and the sort order are applied.
    pub fn tab_indices(&self) -> Vec<usize> {
        match self.library_tab {
            LibraryTab::Favourites => store::resolve_paths(&self.store.favourites, &self.tracks),
            LibraryTab::RecentlyPlayed => self.recently_played_indices(),
            _ => match self.selected_folder_filter.as_ref() {
                Some(folder) => self
                    .library_indices()
                    .into_iter()
                    .filter(|&index| self.tracks[index].path.starts_with(folder))
                    .collect(),
                None => self.library_indices(),
            },
        }
    }

    /// Whether a navigation rail destination is the one on screen.
    pub fn is_current_destination(&self, destination: NavDestination) -> bool {
        if self.settings_open {
            return false;
        }
        match destination {
            NavDestination::Playlists => self.active_tab == ActiveTab::Playlists,
            NavDestination::Discover => self.active_tab == ActiveTab::Discover,
            NavDestination::Library => {
                self.active_tab == ActiveTab::Library
                    && matches!(self.library_tab, LibraryTab::Music | LibraryTab::AllSongs)
            }
            other => {
                self.active_tab == ActiveTab::Library
                    && other.library_tab() == Some(self.library_tab)
            }
        }
    }

    pub fn navigate(&mut self, destination: NavDestination, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.sort_menu_open = false;
        self.media_menu_open = false;
        match destination {
            NavDestination::Playlists => {
                self.active_tab = ActiveTab::Playlists;
                self.playlist_detail = None;
            }
            NavDestination::Discover => {
                self.active_tab = ActiveTab::Discover;
                if self.discover_request == 0 {
                    self.load_discover(String::new(), cx);
                }
            }
            other => {
                self.active_tab = ActiveTab::Library;
                self.library_detail = None;
                if let Some(tab) = other.library_tab() {
                    self.library_tab = tab;
                }
            }
        }
        cx.notify();
    }

    /// Shows the full player screen; does nothing until a song is loaded.
    pub fn open_player(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.active_tab = ActiveTab::Player;
        if self.lyrics_open {
            self.refresh_lyrics(cx);
        }
        cx.notify();
    }

    pub fn set_sort_mode(&mut self, mode: SortMode, cx: &mut Context<Self>) {
        self.sort_mode = mode;
        self.sort_menu_open = false;
        cx.notify();
    }

    pub fn set_folder_filter(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.selected_folder_filter = folder;
        self.media_menu_open = false;
        cx.notify();
    }

    pub fn close_menus(&mut self, cx: &mut Context<Self>) {
        if self.sort_menu_open || self.media_menu_open {
            self.sort_menu_open = false;
            self.media_menu_open = false;
            cx.notify();
        }
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.store.shuffle = !self.store.shuffle;
        self.save_current_store(cx);
    }

    /// Repeat button: Off -> All -> One -> Off.
    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.store.repeat = self.store.repeat.cycle();
        self.save_current_store(cx);
    }

    pub fn toggle_queue_panel(&mut self, cx: &mut Context<Self>) {
        self.queue_open = !self.queue_open;
        cx.notify();
    }

    /// Position of the playing song inside the queue.
    pub fn queue_position(&self) -> Option<usize> {
        let current = self.current?;
        self.queue.iter().position(|&index| index == current)
    }

    /// The playing song followed by everything still to come.
    pub fn upcoming_queue(&self) -> Vec<usize> {
        match self.queue_position() {
            Some(position) => self.queue[position..].to_vec(),
            None => self.queue.clone(),
        }
    }

    pub fn clear_queue(&mut self, cx: &mut Context<Self>) {
        self.queue = self.current.into_iter().collect();
        cx.notify();
    }

    pub fn add_to_queue(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tracks.len() && !self.queue.contains(&index) {
            self.queue.push(index);
        }
        cx.notify();
    }

    pub fn play_next(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tracks.len() {
            return;
        }
        self.queue.retain(|&queued| queued != index);
        match self.queue_position() {
            Some(position) => self.queue.insert(position + 1, index),
            None => self.queue.insert(0, index),
        }
        cx.notify();
    }

    pub fn remove_from_queue(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.current == Some(index) {
            return;
        }
        self.queue.retain(|&queued| queued != index);
        cx.notify();
    }

    /// Seeks the playing song to `fraction` of its duration.
    pub fn seek_fraction(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let Some(total) = self.player.duration().filter(|total| !total.is_zero()) else {
            return;
        };
        self.seek_to(scale_duration(total, fraction), cx);
    }

    pub(crate) fn seek_to(&mut self, target: Duration, cx: &mut Context<Self>) {
        if let Err(error) = self.player.seek(target) {
            self.error = Some(format!("{error:#}"));
        }
        cx.notify();
    }

    pub fn begin_slider_drag(&mut self, kind: SliderKind, x: Pixels, cx: &mut Context<Self>) {
        if kind == SliderKind::Seek && !self.can_seek() {
            return;
        }
        self.slider_drag = Some(kind);
        self.drag_slider_to(x, cx);
    }

    fn can_seek(&self) -> bool {
        self.player.duration().is_some_and(|total| !total.is_zero())
    }

    pub fn drag_slider_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(kind) = self.slider_drag else {
            return;
        };
        let bounds = match kind {
            SliderKind::Seek => self.seek_bounds,
            SliderKind::Volume => self.volume_bounds,
        };
        let Some(fraction) = bounds.and_then(|bounds| player_bar::slider_fraction(x, bounds))
        else {
            return;
        };
        match kind {
            SliderKind::Seek => {
                if self.seek_preview != Some(fraction) {
                    self.seek_preview = Some(fraction);
                    cx.notify();
                }
            }
            SliderKind::Volume => self.set_volume(fraction, cx),
        }
    }

    /// Ends a slider drag; a seek drag commits its single seek here.
    pub fn end_slider_drag(&mut self, x: Option<Pixels>, cx: &mut Context<Self>) {
        if self.slider_drag.is_none() {
            return;
        }
        if let Some(x) = x {
            self.drag_slider_to(x, cx);
        }
        let kind = self.slider_drag.take();
        let preview = self.seek_preview.take();
        if let (Some(SliderKind::Seek), Some(fraction)) = (kind, preview) {
            self.seek_fraction(fraction, cx);
        }
        cx.notify();
    }

    fn cancel_seek_drag(&mut self) {
        if self.slider_drag == Some(SliderKind::Seek) {
            self.slider_drag = None;
        }
        self.seek_preview = None;
    }

    pub fn toggle_lyrics(&mut self, cx: &mut Context<Self>) {
        self.lyrics_open = !self.lyrics_open;
        if self.lyrics_open {
            self.refresh_lyrics(cx);
        } else {
            self.lyrics.search_open = false;
        }
        cx.notify();
    }

    /// Opens the per-song action sheet behind a row's "more" button.
    pub fn song_actions_dialog(
        &mut self,
        index: usize,
        playlist: Option<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tracks.len() {
            return;
        }
        self.song_menu = Some(SongMenu { index, playlist });
        cx.notify();
    }

    pub fn close_song_menu(&mut self, cx: &mut Context<Self>) {
        if self.song_menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn is_favourite(&self, index: usize) -> bool {
        self.tracks
            .get(index)
            .is_some_and(|track| self.favourites_set.contains(&track.path))
    }

    fn rebuild_favourite_set(&mut self) {
        self.favourites_set = self.store.favourites.iter().cloned().collect();
    }

    fn save_store(&mut self, next: Store, cx: &mut Context<Self>) -> bool {
        let result = self
            .store_path
            .as_ref()
            .ok_or_else(|| {
                anyhow::anyhow!("Playlist storage unavailable; saved data has not been overwritten")
            })
            .and_then(|path| next.save(path));
        match result {
            Ok(()) => {
                self.store = next;
                self.data_generation = self.data_generation.wrapping_add(1);
                self.rebuild_favourite_set();
                self.error = None;
                cx.notify();
                true
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                cx.notify();
                false
            }
        }
    }

    pub fn save_current_store(&mut self, cx: &mut Context<Self>) -> bool {
        let store = self.store.clone();
        self.save_store(store, cx)
    }

    #[allow(dead_code)]
    pub fn open_settings(
        &mut self,
        category: crate::views::settings::SettingsCategory,
        cx: &mut Context<Self>,
    ) {
        self.settings_open = true;
        self.equalizer_open = false;
        self.settings_category = category;
        self.settings_selected_index = 0;
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        // Closing with Escape can leave a key field without it ever blurring.
        self.save_api_keys(cx);
        cx.notify();
    }

    fn api_key_input(
        saved: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let saved = saved.to_owned();
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Not set: using Noir Player's server")
                .masked(true)
                .default_value(saved)
        })
    }

    fn api_key_event(
        &mut self,
        field: ApiKeyField,
        input: &Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let value = input.read(cx).value().trim().to_owned();
                let saved = match field {
                    ApiKeyField::LastFm => &mut self.store.lastfm_api_key,
                };
                if *saved != value {
                    *saved = value;
                    self.api_keys_dirty = true;
                    cx.notify();
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => self.save_api_keys(cx),
            InputEvent::Focus => {}
        }
    }

    fn save_api_keys(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.api_keys_dirty) {
            self.save_current_store(cx);
        }
    }

    fn api_key_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.lastfm_key_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }

    /// Chooses what Discover downloads and saves it.
    pub fn set_discover_format(
        &mut self,
        format: crate::ytdlp::AudioFormat,
        cx: &mut Context<Self>,
    ) {
        if self.store.discover_format != format {
            self.store.discover_format = format;
            self.save_current_store(cx);
        }
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            self.equalizer_open = false;
        }
        cx.notify();
    }

    pub fn effective_music_folders(&self) -> Vec<PathBuf> {
        let mut folders = self.store.all_music_folders();
        if folders.is_empty() {
            if let Some(default_folder) = media::default_music_folder() {
                folders.push(default_folder);
            }
        }
        folders
    }

    pub fn effective_download_folder(&self) -> PathBuf {
        if let Some(folder) = self.store.download_folder.as_ref() {
            if folder.is_dir() {
                return folder.clone();
            }
        }
        media::default_music_folder().unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn add_music_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        if !this.store.music_folders.contains(&path) {
                            let mut next = this.store.clone();
                            if next.music_folders.is_empty() {
                                if let Some(default_folder) = media::default_music_folder() {
                                    if default_folder != path {
                                        next.music_folders.push(default_folder);
                                    }
                                }
                            }
                            next.music_folders.push(path);
                            this.save_store(next, cx);
                            this.rescan(cx);
                        }
                    });
                }
            }
        })
        .detach();
    }

    pub fn remove_music_folder(&mut self, folder: &std::path::Path, cx: &mut Context<Self>) {
        let mut next = self.store.clone();
        next.music_folders.retain(|p| p != folder);
        if next.music_folder.as_deref() == Some(folder) {
            next.music_folder = None;
        }
        self.save_store(next, cx);
        self.rescan(cx);
    }

    pub fn change_download_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        let mut next = this.store.clone();
                        next.download_folder = Some(path);
                        this.save_store(next, cx);
                    });
                }
            }
        })
        .detach();
    }

    pub fn reset_download_folder(&mut self, cx: &mut Context<Self>) {
        let mut next = self.store.clone();
        next.download_folder = None;
        self.save_store(next, cx);
    }

    pub fn set_theme_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let mut next = self.store.clone();
        next.theme_mode = mode.to_string();
        crate::views::ui::apply_theme(mode, cx);
        self.save_store(next, cx);
    }

    pub fn open_equalizer(&mut self, cx: &mut Context<Self>) {
        self.equalizer_open = true;
        self.settings_open = false;
        cx.notify();
    }

    pub fn close_equalizer(&mut self, cx: &mut Context<Self>) {
        self.equalizer_open = false;
        cx.notify();
    }

    pub fn toggle_equalizer(&mut self, cx: &mut Context<Self>) {
        self.equalizer_open = !self.equalizer_open;
        if self.equalizer_open {
            self.settings_open = false;
        }
        cx.notify();
    }

    pub fn skip_forward(&mut self, cx: &mut Context<Self>) {
        let offset = Duration::from_secs(self.store.seek_interval_seconds as u64);
        if self.player.skip_forward(offset).is_ok() {
            cx.notify();
        }
    }

    pub fn skip_backward(&mut self, cx: &mut Context<Self>) {
        let offset = Duration::from_secs(self.store.seek_interval_seconds as u64);
        if self.player.skip_backward(offset).is_ok() {
            cx.notify();
        }
    }

    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0.0, 1.0);
        self.volume = volume;
        self.store.volume = volume;
        self.player.set_volume(volume);
        self.volume_hud_until = Some(std::time::Instant::now() + VOLUME_HUD_DURATION);
        self.settle_volume(cx);
        cx.notify();
    }

    /// Hides the volume readout and saves the new volume once the changes stop,
    /// with one waiter and one write per gesture however many steps it took.
    fn settle_volume(&mut self, cx: &mut Context<Self>) {
        if self.volume_settling {
            return;
        }
        self.volume_settling = true;
        cx.spawn(async move |this, cx| {
            loop {
                let remaining = this
                    .update(cx, |this, _| {
                        this.volume_hud_until
                            .map(|until| until.saturating_duration_since(std::time::Instant::now()))
                    })
                    .ok()
                    .flatten();
                match remaining {
                    // The deadline moved while waiting, so the volume is still
                    // being turned; wait out the rest of it instead of writing
                    // a value that is about to change again.
                    Some(remaining) if !remaining.is_zero() => {
                        smol::Timer::after(remaining.max(Duration::from_millis(16))).await;
                    }
                    _ => break,
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.volume_settling = false;
                this.save_current_store(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn adjust_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.volume + delta).clamp(0.0, 1.0);
        let rounded = (next * 20.0).round() / 20.0;
        self.set_volume(rounded, cx);
    }

    pub fn toggle_favourite(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let mut next = self.store.clone();
        if next.favourites.contains(&track.path) {
            next.favourites.retain(|path| path != &track.path);
        } else {
            next.favourites.push(track.path.clone());
        }
        self.save_store(next, cx);
    }

    pub fn remove_from_playlist(
        &mut self,
        name: &str,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut next = self.store.clone();
        let Some(playlist) = next
            .playlists
            .iter_mut()
            .find(|playlist| playlist.name == name)
        else {
            return false;
        };
        playlist.paths.retain(|saved| saved != path);
        self.save_store(next, cx)
    }

    pub fn create_playlist_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Playlist name"));
        let error = cx.new(|_| None::<String>);
        let weak = cx.entity().downgrade();
        let enter_error = error.clone();
        self.dialog_subscription = Some(cx.subscribe_in(
            &input,
            window,
            move |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    if this.create_named_playlist(&input.read(cx).value(), &enter_error, cx) {
                        window.close_dialog(cx);
                    }
                }
                InputEvent::Change => {
                    enter_error.update(cx, |error, cx| {
                        *error = None;
                        cx.notify();
                    });
                    cx.notify();
                }
                _ => {}
            },
        ));
        input.update(cx, |input, cx| input.focus(window, cx));
        window.open_dialog(cx, move |dialog, _, cx| {
            let weak = weak.clone();
            let submit_input = input.clone();
            let submit_error = error.clone();
            dialog
                .title("New playlist")
                .child(Input::new(&input))
                .children(error.read(cx).clone().map(|message| {
                    div()
                        .text_sm()
                        .text_color(crate::views::ui::red())
                        .child(message)
                }))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text("Create")
                        .show_cancel(true),
                )
                .on_ok(move |_, _, cx| {
                    let name = submit_input.read(cx).value();
                    weak.update(cx, |this, cx| {
                        this.create_named_playlist(&name, &submit_error, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn create_named_playlist(
        &mut self,
        name: &str,
        dialog_error: &Entity<Option<String>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut next = self.store.clone();
        let result = next.create_playlist(name);
        let success = match result {
            Ok(name) => {
                if self.save_store(next, cx) {
                    self.playlist_detail = Some(name);
                    self.active_tab = ActiveTab::Playlists;
                    true
                } else {
                    dialog_error.update(cx, |error, cx| {
                        *error = self.error.clone();
                        cx.notify();
                    });
                    false
                }
            }
            Err(error) => {
                dialog_error.update(cx, |message, cx| {
                    *message = Some(error.to_string());
                    cx.notify();
                });
                false
            }
        };
        cx.notify();
        success
    }

    pub fn add_to_playlist_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let path = track.path.clone();
        let title = track.title.clone();
        let choices: Vec<_> = self
            .store
            .playlists
            .iter()
            .map(|playlist| (playlist.name.clone(), playlist.paths.contains(&path)))
            .collect();
        let weak = cx.entity().downgrade();
        let error = cx.new(|_| None::<String>);
        window.open_dialog(cx, move |dialog, _, cx| {
            let mut list = v_flex()
                .id("playlist-choices")
                .max_h(px(300.0))
                .overflow_y_scrollbar()
                .gap(px(2.0));
            if choices.is_empty() {
                list = list.child("No playlists yet. Create one in Playlists first.");
            }
            for (name, contains) in &choices {
                let name = name.clone();
                let path = path.clone();
                let weak = weak.clone();
                let error = error.clone();
                let item = crate::views::ui::MenuItem::new(
                    SharedString::from(format!("choose-{name}")),
                    gpui_kit::assets::IconName::ListMusic,
                    name.clone(),
                )
                .tab_stop(true)
                .disabled(*contains);
                let item = if *contains {
                    item.trailing("(already added)")
                } else {
                    item
                };
                list = list.child(item.on_click(move |_, window, cx| {
                    let success = weak
                        .update(cx, |this, cx| {
                            let mut next = this.store.clone();
                            let Some(playlist) = next
                                .playlists
                                .iter_mut()
                                .find(|playlist| playlist.name == name)
                            else {
                                return false;
                            };
                            if !playlist.paths.contains(&path) {
                                playlist.paths.push(path.clone());
                            }
                            let saved = this.save_store(next, cx);
                            if !saved {
                                error.update(cx, |error, cx| {
                                    *error = this.error.clone();
                                    cx.notify();
                                });
                            }
                            saved
                        })
                        .unwrap_or(false);
                    if success {
                        window.close_dialog(cx);
                    }
                }));
            }
            dialog
                .title(format!("Add {title} to playlist"))
                .child(list)
                .children(error.read(cx).clone().map(|message| {
                    div()
                        .text_sm()
                        .text_color(crate::views::ui::red())
                        .child(message)
                }))
                .button_props(DialogButtonProps::default().ok_text("Done"))
        });
    }

    pub fn tick(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;

        if let Some(job) = self.discover_jobs.current() {
            if let Ok(progress) = job.progress.lock() {
                let next = progress.clone();
                if self.discover_audio_status.as_deref() != Some(next.as_str()) {
                    self.discover_audio_status = Some(next);
                    dirty = true;
                }
            }
        }
        if let Some(job) = self.update_job.as_ref() {
            if matches!(
                self.update_status,
                crate::update::UpdateStatus::Downloading { .. }
            ) {
                use std::sync::atomic::Ordering;
                let next = crate::update::UpdateStatus::Downloading {
                    received: job.received.load(Ordering::Relaxed),
                    total: job.total.load(Ordering::Relaxed),
                };
                if self.update_status != next {
                    self.update_status = next;
                    dirty = true;
                }
            }
        }
        match self.player.poll() {
            media::Polled::Unchanged => {}
            media::Polled::Changed => dirty = true,
            // Headphones pulled or switched off: stay paused, and don't let a
            // preview still being prepared start on the speakers.
            media::Polled::Unplugged => {
                self.cancel_preparing_audio(cx);
                self.cancel_seek_drag();
                self.is_playing = false;
                dirty = true;
            }
        }
        if self.is_playing && self.player.is_finished() {
            self.cancel_seek_drag();
            self.track_finished(cx);
            dirty = true;
        }
        // The scrubber / time labels only move while audio is actually playing.
        if self.is_playing {
            dirty = true;
        }
        if dirty {
            cx.notify();
        }
    }

    pub fn play_collection(&mut self, indices: Vec<usize>, index: usize, cx: &mut Context<Self>) {
        let queue: Vec<_> = indices
            .into_iter()
            .filter(|&index| index < self.tracks.len())
            .collect();
        if queue.contains(&index) && self.load_index(index, cx) {
            self.queue = queue;
        }
    }

    pub fn play_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.load_index(index, cx) {
            self.queue = if self
                .tracks
                .get(index)
                .is_some_and(|t| media::is_discover_preview(&t.path))
            {
                vec![index]
            } else {
                self.library_indices()
            };
        }
    }

    /// Loads a song and leaves it paused at the start, for "Resume on
    /// startup". Nothing is recorded as played, because nothing played.
    fn cue_index(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let loaded = match self.tracks.get(index) {
            Some(track) => self.player.load(&track.path).is_ok(),
            None => false,
        };
        if !loaded {
            return false;
        }
        self.player.set_volume(self.volume);
        self.cancel_seek_drag();
        self.current = Some(index);
        self.is_playing = false;
        cx.notify();
        true
    }

    /// Re-opens the song played most recently, paused and queued, when the
    /// setting asks for it. Runs once per launch, after the first scan, and
    /// only when nothing is already playing.
    fn resume_last_song(&mut self, cx: &mut Context<Self>) {
        if self.resume_attempted {
            return;
        }
        self.resume_attempted = true;
        if !self.store.resume_last_song || self.current.is_some() {
            return;
        }
        let Some(index) = self.recently_played_indices().first().copied() else {
            return;
        };
        if self.cue_index(index, cx) {
            self.queue = self.library_indices();
        }
    }

    fn load_index(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        self.cancel_preparing_audio(cx);
        let result = match self.tracks.get(index) {
            Some(track) => self.player.load(&track.path),
            None => Err(anyhow::anyhow!(
                "This song is no longer in the library; rescan the Music folder"
            )),
        };
        match result {
            Ok(()) => {
                self.player.set_volume(self.volume);
                self.player.play();
                self.cancel_seek_drag();
                self.current = Some(index);
                self.is_playing = true;
                self.error = None;
                if let Some(path) = self.tracks.get(index).map(|track| track.path.clone()) {
                    let mut next = self.store.clone();
                    next.remember_played(&path);
                    self.save_store(next, cx);
                }
                if self.lyrics_open {
                    self.refresh_lyrics(cx);
                }
                cx.notify();
                true
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                cx.notify();
                false
            }
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        self.cancel_preparing_audio(cx);
        if let Some(index) = self.current {
            if self.player.is_finished() {
                self.load_index(index, cx);
            } else {
                if self.is_playing {
                    self.player.pause();
                } else {
                    self.player.play();
                }
                self.is_playing = !self.is_playing;
                cx.notify();
            }
        }
    }

    /// The playing song ran to its end on its own (not a Next press).
    fn track_finished(&mut self, cx: &mut Context<Self>) {
        let action = finished_action(
            self.store.repeat,
            self.queue_position(),
            self.queue.len(),
            self.store.shuffle,
            shuffle_seed(),
        );
        match action {
            FinishedAction::Stop => self.stop_at_start(cx),
            FinishedAction::Replay => {
                if !self.restart_current(cx) {
                    self.stop_playback(cx);
                }
            }
            FinishedAction::Play(position) => self.play_queue_position(position, cx),
        }
    }

    /// Repeat Off: rewinds the finished song and leaves it paused at 0:00, so
    /// Play starts it again and the seek bar keeps working.
    pub(crate) fn stop_at_start(&mut self, cx: &mut Context<Self>) {
        let cued = match self.current {
            Some(index) => self.cue_index(index, cx),
            None => false,
        };
        if !cued {
            self.stop_playback(cx);
        }
    }

    /// Repeat One: reloads the same song from the start. Unlike `load_index`
    /// it leaves Recently played (the song is already at the top) and lyrics
    /// alone, and `current` never changes, so the cover art stays put.
    fn restart_current(&mut self, cx: &mut Context<Self>) -> bool {
        let loaded = match self.current.and_then(|index| self.tracks.get(index)) {
            Some(track) => self.player.load(&track.path).is_ok(),
            None => false,
        };
        if !loaded {
            return false;
        }
        self.player.set_volume(self.volume);
        self.player.play();
        self.cancel_seek_drag();
        self.is_playing = true;
        cx.notify();
        true
    }

    pub(crate) fn stop_playback(&mut self, cx: &mut Context<Self>) {
        self.is_playing = false;
        self.player.pause();
        cx.notify();
    }

    fn play_queue_position(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(&index) = self.queue.get(position) {
            if !self.load_index(index, cx) {
                self.stop_playback(cx);
            }
        }
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.queue_position() else {
            return;
        };
        match next_position(
            position,
            self.queue.len(),
            self.store.shuffle,
            self.store.repeat == RepeatMode::All,
            shuffle_seed(),
        ) {
            Some(next) => self.play_queue_position(next, cx),
            None => self.stop_playback(cx),
        }
    }

    pub fn prev(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.queue_position() else {
            return;
        };
        let previous = if position == 0 && self.store.repeat == RepeatMode::All {
            self.queue.len().saturating_sub(1)
        } else {
            position.saturating_sub(1)
        };
        if let Some(&index) = self.queue.get(previous) {
            self.load_index(index, cx);
        }
    }

    pub fn progress(&self) -> f32 {
        if let Some(preview) = self.seek_preview {
            return preview.clamp(0.0, 1.0);
        }
        if self.current.is_none() {
            return 0.0;
        }
        let total = self.player.duration().unwrap_or(Duration::from_secs(1));
        if total.is_zero() {
            0.0
        } else {
            (self.player.position().as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
        }
    }

    pub fn times(&self) -> (String, String) {
        let fmt = |d: Duration| format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60);
        let total = self.player.duration().unwrap_or_default();
        let elapsed = match self.seek_preview {
            Some(preview) => scale_duration(total, preview),
            None => self.player.position(),
        };
        (fmt(elapsed), fmt(total))
    }

    /// Peak meter of the audio being played, for the waveform strips.
    pub fn audio_meter(&self) -> Option<crate::media::LevelMeter> {
        Some(self.player.meter())
    }

    pub fn now_playing(&self) -> Option<&Track> {
        self.current.and_then(|index| self.tracks.get(index))
    }

    /// The now-playing cover at the size the hero draws it. Built on the way to
    /// the screen rather than at scan time, so a library's worth of covers is
    /// never held at hero resolution, and released as soon as the track changes.
    pub fn hero_cover(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<std::sync::Arc<RenderImage>> {
        let Some((path, bytes)) = self
            .now_playing()
            .map(|track| (track.path.clone(), track.artwork.clone()))
        else {
            self.release_hero_cover(window, cx);
            return None;
        };
        if let Some((cached, image)) = &self.hero_cover {
            if *cached == path {
                return Some(image.clone());
            }
        }
        self.release_hero_cover(window, cx);
        let image = std::sync::Arc::new(crate::media::hero_image(&bytes?)?);
        self.hero_cover = Some((path, image.clone()));
        Some(image)
    }

    /// Queues the covers of the library being replaced for texture release. A
    /// rescan builds fresh images for the same albums, so without this every
    /// rescan would strand a library's worth of textures. A cover the new
    /// library still shares is simply re-uploaded on the next frame.
    fn retire_covers(&mut self, next: &[Track]) {
        let kept: std::collections::HashSet<*const RenderImage> = next
            .iter()
            .filter_map(|track| track.artwork_image.as_ref())
            .map(std::sync::Arc::as_ptr)
            .collect();
        for track in &self.tracks {
            let Some(cover) = &track.artwork_image else {
                continue;
            };
            if kept.contains(&std::sync::Arc::as_ptr(cover)) {
                continue;
            }
            if !self
                .retired_covers
                .iter()
                .any(|queued| std::sync::Arc::ptr_eq(queued, cover))
            {
                self.retired_covers.push(cover.clone());
            }
        }
    }

    fn release_retired_covers(&mut self, window: &mut Window) {
        for cover in self.retired_covers.drain(..) {
            let _ = window.drop_image(cover);
        }
        for thumb in self.discover_art.take_retired() {
            let _ = window.drop_image(thumb);
        }
    }

    fn release_hero_cover(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        if let Some((_, image)) = self.hero_cover.take() {
            // Dropping the `Arc` frees the pixels, but the renderer's texture
            // for them lives until this call; nothing else will make it.
            let _ = window.drop_image(image);
        }
    }
}

/// `Err` when the art couldn't be fetched, so it is worth asking again later.
fn load_discover_art(track: &crate::api::Track) -> Result<Option<std::sync::Arc<RenderImage>>, ()> {
    let Some(url) = crate::api::fetch_art_url(track).map_err(|_| ())? else {
        return Ok(None);
    };
    let mut bytes = crate::api::fetch_art_bytes(&url).map_err(|_| ())?;
    if track.youtube_id().is_some() {
        // YouTube's frames are widescreen; Discover draws squares.
        bytes = crate::api::square_jpeg(&bytes).ok_or(())?;
    }
    Ok(crate::media::discover_thumb(&bytes))
}

impl Render for NoirPlayerModel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.release_retired_covers(window);
        let light = matches!(cx.theme().mode, gpui_kit::component::ThemeMode::Light);
        if self.titlebar_light != Some(light) {
            self.titlebar_light = Some(light);
            crate::titlebar::tint(window, light);
        }
        let active_tab = self.active_tab;
        let dialog_layer = Root::render_dialog_layer(window, cx);

        if self.install_notice.is_some() {
            // Enter and Escape dismiss the notice, so it holds focus even
            // above Settings.
            if !self.install_notice_focus_handle.is_focused(window) {
                window.focus(&self.install_notice_focus_handle, cx);
            }
        } else if self.update_dialog_open {
            // Drawn above Settings and the equalizer; once it closes, the
            // branches below hand focus back to whatever is underneath.
            if !self.update_focus_handle.is_focused(window) {
                window.focus(&self.update_focus_handle, cx);
            }
        } else if self.equalizer_open {
            if !self.equalizer_focus_handle.is_focused(window) {
                window.focus(&self.equalizer_focus_handle, cx);
            }
        } else if self.settings_open {
            let search_focused = self
                .settings_search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            if !search_focused
                && !self.api_key_input_focused(window, cx)
                && !self.settings_focus_handle.is_focused(window)
            {
                window.focus(&self.settings_focus_handle, cx);
            }
        } else {
            let lib_search_focused = self
                .library_search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            let disc_search_focused = self
                .discover_search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            // The search boxes are not on the player screen, so focus left in one
            // would swallow Escape and the playback keys there.
            let lyrics_search_focused = self.lyrics_search_focused(window, cx);
            let search_keeps_focus = if active_tab == ActiveTab::Player {
                lyrics_search_focused && self.lyrics.search_open
            } else {
                lib_search_focused || disc_search_focused
            };
            if !search_keeps_focus && !self.root_focus_handle.is_focused(window) {
                window.focus(&self.root_focus_handle, cx);
            }
        }

        let show_volume_hud = self
            .volume_hud_until
            .is_some_and(|until| std::time::Instant::now() < until);
        let is_light = matches!(cx.theme().mode, gpui_kit::component::ThemeMode::Light);

        v_flex()
            .id("app-root")
            .track_focus(&self.root_focus_handle)
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // Buttons keep focus where it was on purpose, so a click on one would
            // leave a search box focused and the playback keys typing into it.
            // Every click therefore leaves the text box first; a click on a text
            // box puts its focus straight back before anything reads it.
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                if window.has_focused_input(cx) {
                    window.focus(&this.root_focus_handle, cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let is_typing = this
                    .library_search
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
                    || this
                        .discover_search
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    || this
                        .settings_search
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    || this.lyrics_search_focused(window, cx);

                let k = event.keystroke.key.trim();
                let ctrl_or_cmd =
                    event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                let shift = event.keystroke.modifiers.shift;
                let alt = event.keystroke.modifiers.alt;

                if (k.eq_ignore_ascii_case("escape") || k.eq_ignore_ascii_case("esc"))
                    && this.lyrics.search_open
                    && this.lyrics_search_focused(window, cx)
                {
                    this.close_lyrics_search(window, cx);
                    cx.stop_propagation();
                } else if k.eq_ignore_ascii_case("escape") || k.eq_ignore_ascii_case("esc") {
                    let action = escape_action(EscapeContext {
                        song_menu: this.song_menu.is_some(),
                        update_dialog: this.update_dialog_open,
                        update_busy: this.update_status.is_busy(),
                        equalizer: this.equalizer_open,
                        settings: this.settings_open,
                        // A dialog handles its own Escape.
                        library_menu: (this.sort_menu_open || this.media_menu_open)
                            && this.active_tab == ActiveTab::Library
                            && !window.has_active_dialog(cx),
                        on_player: this.active_tab == ActiveTab::Player,
                        typing: is_typing,
                    });
                    match action {
                        EscapeAction::CloseSongMenu => this.close_song_menu(cx),
                        EscapeAction::CloseUpdateDialog => {
                            this.update_dialog_open = false;
                            cx.notify();
                        }
                        EscapeAction::KeepUpdateDialog => {}
                        EscapeAction::CloseEqualizer => this.close_equalizer(cx),
                        EscapeAction::CloseSettings => this.close_settings(cx),
                        EscapeAction::CloseLibraryMenu => this.close_menus(cx),
                        EscapeAction::LeavePlayer => {
                            this.active_tab = ActiveTab::Library;
                            cx.notify();
                        }
                        EscapeAction::Nothing => {}
                    }
                    if action != EscapeAction::Nothing {
                        cx.stop_propagation();
                    }
                } else if ctrl_or_cmd && (k == "," || k.eq_ignore_ascii_case("comma")) {
                    this.toggle_settings(cx);
                    cx.stop_propagation();
                } else if ctrl_or_cmd && k.eq_ignore_ascii_case("e") {
                    this.toggle_equalizer(cx);
                    cx.stop_propagation();
                } else if !is_typing
                    && !ctrl_or_cmd
                    && !alt
                    && !this.settings_open
                    && !this.equalizer_open
                    && !this.update_dialog_open
                    && this.install_notice.is_none()
                {
                    if k.eq_ignore_ascii_case("p") || k == " " || k.eq_ignore_ascii_case("space") {
                        this.toggle_play(cx);
                        cx.stop_propagation();
                    } else if k.eq_ignore_ascii_case("arrowright")
                        || k.eq_ignore_ascii_case("right")
                    {
                        if shift {
                            this.next(cx);
                        } else {
                            this.skip_forward(cx);
                        }
                        cx.stop_propagation();
                    } else if k.eq_ignore_ascii_case("arrowleft") || k.eq_ignore_ascii_case("left")
                    {
                        if shift {
                            this.prev(cx);
                        } else {
                            this.skip_backward(cx);
                        }
                        cx.stop_propagation();
                    } else if k.eq_ignore_ascii_case("arrowup") || k.eq_ignore_ascii_case("up") {
                        this.adjust_volume(0.05, cx);
                        cx.stop_propagation();
                    } else if k.eq_ignore_ascii_case("arrowdown") || k.eq_ignore_ascii_case("down")
                    {
                        this.adjust_volume(-0.05, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .child(if active_tab == ActiveTab::Player {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(player::render_player(self, window, cx))
                    .into_any_element()
            } else {
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .overflow_hidden()
                    .child(sidebar::sidebar(self, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(crate::views::ui::tab_transition(
                                format!("main-tab-{active_tab:?}"),
                                match active_tab {
                                    ActiveTab::Playlists => {
                                        playlists::render_playlists(self, window, cx)
                                    }
                                    ActiveTab::Discover => {
                                        discover::render_discover(self, window, cx)
                                    }
                                    _ => library::render_library(self, window, cx),
                                },
                            )),
                    )
                    .when(self.queue_open, |d| {
                        d.child(queue_panel::queue_panel(self, window, cx))
                    })
                    .when(!self.queue_open, |d| {
                        d.child(queue_panel::queue_handle(self, cx))
                    })
                    .into_any_element()
            })
            .children(self.storage_error.clone().map(|error| {
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_sm()
                    .text_color(crate::views::ui::red())
                    .child(error)
            }))
            .when(!self.player.has_output(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .px(px(12.0))
                        .py(px(6.0))
                        .text_sm()
                        .text_color(crate::views::ui::dynamic_subtitle(is_light))
                        .child(
                            "No audio output found. Playback will continue when one is connected.",
                        ),
                )
            })
            .children(self.error.clone().map(|error| {
                h_flex()
                    .flex_shrink_0()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .child(
                        div()
                            .id("app-error")
                            .flex_1()
                            .min_w_0()
                            .max_h(px(80.0))
                            .overflow_y_scrollbar()
                            .text_sm()
                            .text_color(crate::views::ui::red())
                            .child(error),
                    )
                    .child(crate::views::ui::pill(
                        Button::new("dismiss-error")
                            .label("Dismiss")
                            .px_4()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            })),
                        crate::views::ui::PillTone::Outline,
                        false,
                        cx,
                    ))
            }))
            .when(active_tab != ActiveTab::Player, |d| {
                d.child(player_bar::player_bar(self, cx))
            })
            .children(dialog_layer)
            .when(self.song_menu.is_some(), |d| {
                d.child(crate::views::song_menu::render_song_menu(self, cx))
            })
            .when(self.equalizer_open, |d| {
                d.child(crate::views::equalizer::render_equalizer_modal(self, cx))
            })
            .when(self.settings_open, |d| {
                d.child(crate::views::settings::render_settings_modal(
                    self, window, cx,
                ))
            })
            .when(self.update_dialog_open, |d| {
                d.child(crate::views::update::render_update_modal(self, cx))
            })
            .when(self.install_notice.is_some(), |d| {
                d.child(crate::views::update::render_install_notice_modal(self, cx))
            })
            .when(show_volume_hud, |d| {
                d.child(volume_hud(self.volume, is_light))
            })
            .child(slider_drag_listener(cx.entity()))
    }
}

/// Window-level mouse listeners that carry a slider drag past the track's own
/// bounds; a move with the left button up (released off-window) ends it.
fn slider_drag_listener(entity: Entity<NoirPlayerModel>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moves = entity.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                moves.update(cx, |this, cx| {
                    if this.slider_drag.is_none() {
                        return;
                    }
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_slider_to(event.position.x, cx);
                    } else {
                        this.end_slider_drag(None, cx);
                    }
                });
            });
            let releases = entity.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                    return;
                }
                releases.update(cx, |this, cx| {
                    this.end_slider_drag(Some(event.position.x), cx);
                });
            });
        },
    )
    .absolute()
    .size(px(0.0))
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn volume_hud(volume: f32, is_light: bool) -> Div {
    let pct = (volume * 100.0).round() as u32;
    let icon = if volume == 0.0 {
        gpui_kit::assets::IconName::VolumeX
    } else if volume < 0.5 {
        gpui_kit::assets::IconName::Volume1
    } else {
        gpui_kit::assets::IconName::Volume2
    };

    div()
        .absolute()
        .top(px(24.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            h_flex()
                .items_center()
                .gap(px(12.0))
                .px(px(16.0))
                .py(px(8.0))
                .rounded_full()
                .bg(if is_light { c(0xFFFFFF) } else { c(0x131317) })
                .border(px(1.0))
                .border_color(if is_light { c(0xE4E4E7) } else { c(0x2E2E33) })
                .shadow(vec![BoxShadow::new(
                    px(0.0),
                    px(8.0),
                    hsla(0.0, 0.0, 0.0, 0.35),
                )
                .blur_radius(px(20.0))])
                .child(
                    div()
                        .text_color(if is_light {
                            c(0x18181B)
                        } else {
                            crate::views::ui::white(0.9)
                        })
                        .child(crate::views::ui::icon_text(icon, 18.0)),
                )
                .child(
                    div()
                        .w(px(110.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(if is_light { c(0xE4E4E7) } else { c(0x222227) })
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .bg(crate::views::ui::red())
                                .rounded_full()
                                .w(relative(volume)),
                        ),
                )
                .child(
                    div()
                        .w(px(38.0))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_light {
                            c(0x18181B)
                        } else {
                            crate::views::ui::white(1.0)
                        })
                        .child(format!("{pct}%")),
                ),
        )
}

/// `fraction` of `total`; `Duration::mul_f32` panics on NaN or infinity.
fn scale_duration(total: Duration, fraction: f32) -> Duration {
    if fraction.is_finite() {
        total.mul_f32(fraction.clamp(0.0, 1.0))
    } else {
        Duration::ZERO
    }
}

fn shuffle_seed() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as usize
}

/// Queue position after `position`: a random other song when shuffling,
/// otherwise the next one, wrapping to the start only when `wrap` is set.
/// `None` means the end of the queue was reached.
fn next_position(
    position: usize,
    len: usize,
    shuffle: bool,
    wrap: bool,
    seed: usize,
) -> Option<usize> {
    if shuffle && len > 1 {
        Some((position + 1 + seed % (len - 1)) % len)
    } else if position + 1 < len {
        Some(position + 1)
    } else if wrap && len > 0 {
        Some(0)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FinishedAction {
    /// Stay on the finished song, paused.
    Stop,
    /// Play the finished song again from the start.
    Replay,
    /// Play the song at this queue position.
    Play(usize),
}

/// What to do when the song at queue `position` finishes by itself.
fn finished_action(
    mode: RepeatMode,
    position: Option<usize>,
    len: usize,
    shuffle: bool,
    seed: usize,
) -> FinishedAction {
    match mode {
        RepeatMode::Off => FinishedAction::Stop,
        RepeatMode::One => FinishedAction::Replay,
        RepeatMode::All => {
            match position.and_then(|position| next_position(position, len, shuffle, true, seed)) {
                Some(next) if Some(next) == position => FinishedAction::Replay,
                Some(next) => FinishedAction::Play(next),
                None => FinishedAction::Stop,
            }
        }
    }
}

#[cfg(test)]
mod repeat_tests {
    use super::{finished_action, next_position, FinishedAction, RepeatMode};

    #[test]
    fn repeat_off_stops_when_a_song_ends_anywhere_in_the_queue() {
        for position in [Some(0), Some(2), Some(4), None] {
            for shuffle in [false, true] {
                assert_eq!(
                    finished_action(RepeatMode::Off, position, 5, shuffle, 7),
                    FinishedAction::Stop
                );
            }
        }
    }

    #[test]
    fn repeat_one_replays_the_same_song() {
        for position in [Some(0), Some(4), None] {
            for shuffle in [false, true] {
                assert_eq!(
                    finished_action(RepeatMode::One, position, 5, shuffle, 3),
                    FinishedAction::Replay
                );
            }
        }
    }

    #[test]
    fn repeat_all_advances_and_wraps_at_the_end() {
        let all = |position, len| finished_action(RepeatMode::All, Some(position), len, false, 0);
        assert_eq!(all(0, 5), FinishedAction::Play(1));
        assert_eq!(all(3, 5), FinishedAction::Play(4));
        assert_eq!(all(4, 5), FinishedAction::Play(0));
        // A queue of one simply plays that song again.
        assert_eq!(all(0, 1), FinishedAction::Replay);
        assert_eq!(
            finished_action(RepeatMode::All, None, 5, false, 0),
            FinishedAction::Stop
        );
    }

    #[test]
    fn repeat_all_with_shuffle_picks_a_different_song() {
        for seed in 0..20 {
            for position in 0..4 {
                match finished_action(RepeatMode::All, Some(position), 4, true, seed) {
                    FinishedAction::Play(next) => assert!(next != position && next < 4),
                    other => panic!("expected another song, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn manual_next_stops_at_the_end_unless_wrapping() {
        assert_eq!(next_position(1, 3, false, false, 0), Some(2));
        assert_eq!(next_position(2, 3, false, false, 0), None);
        assert_eq!(next_position(2, 3, false, true, 0), Some(0));
        assert_eq!(next_position(0, 0, false, true, 0), None);
    }
}

#[cfg(test)]
mod escape_tests {
    use super::{escape_action, EscapeAction, EscapeContext};

    fn on_player() -> EscapeContext {
        EscapeContext {
            on_player: true,
            ..EscapeContext::default()
        }
    }

    #[test]
    fn escape_closes_a_library_menu_only_when_nothing_is_above_it() {
        let menu = EscapeContext {
            library_menu: true,
            ..Default::default()
        };
        assert_eq!(escape_action(menu), EscapeAction::CloseLibraryMenu);
        let under_settings = EscapeContext {
            settings: true,
            ..menu
        };
        assert_eq!(escape_action(under_settings), EscapeAction::CloseSettings);
        let under_song_menu = EscapeContext {
            song_menu: true,
            ..menu
        };
        assert_eq!(escape_action(under_song_menu), EscapeAction::CloseSongMenu);
    }

    #[test]
    fn escape_leaves_the_player_when_nothing_else_is_open() {
        assert_eq!(escape_action(on_player()), EscapeAction::LeavePlayer);
    }

    #[test]
    fn escape_does_nothing_off_the_player_screen() {
        assert_eq!(
            escape_action(EscapeContext::default()),
            EscapeAction::Nothing
        );
    }

    #[test]
    fn escape_does_not_leave_the_player_while_typing() {
        let state = EscapeContext {
            typing: true,
            ..on_player()
        };
        assert_eq!(escape_action(state), EscapeAction::Nothing);
    }

    #[test]
    fn overlays_close_before_the_player_and_in_priority_order() {
        let mut state = EscapeContext {
            song_menu: true,
            update_dialog: true,
            equalizer: true,
            settings: true,
            ..on_player()
        };
        let expected = [
            EscapeAction::CloseSongMenu,
            EscapeAction::CloseUpdateDialog,
            EscapeAction::CloseEqualizer,
            EscapeAction::CloseSettings,
            EscapeAction::LeavePlayer,
        ];
        for action in expected {
            assert_eq!(escape_action(state), action);
            match action {
                EscapeAction::CloseSongMenu => state.song_menu = false,
                EscapeAction::CloseUpdateDialog => state.update_dialog = false,
                EscapeAction::CloseEqualizer => state.equalizer = false,
                EscapeAction::CloseSettings => state.settings = false,
                EscapeAction::CloseLibraryMenu => state.library_menu = false,
                _ => {}
            }
        }
    }

    /// A running download is stopped with Cancel, never dismissed by
    /// Escape, and Escape does not reach the overlays underneath either.
    #[test]
    fn escape_keeps_the_update_dialog_while_an_update_is_busy() {
        let busy = EscapeContext {
            update_dialog: true,
            update_busy: true,
            settings: true,
            ..on_player()
        };
        assert_eq!(escape_action(busy), EscapeAction::KeepUpdateDialog);
        let idle = EscapeContext {
            update_busy: false,
            ..busy
        };
        assert_eq!(escape_action(idle), EscapeAction::CloseUpdateDialog);
        // A download running behind a closed dialog does not hold Escape.
        let hidden = EscapeContext {
            update_dialog: false,
            ..busy
        };
        assert_eq!(escape_action(hidden), EscapeAction::CloseSettings);
    }

    #[test]
    fn typing_in_settings_search_still_closes_settings() {
        let state = EscapeContext {
            settings: true,
            typing: true,
            ..EscapeContext::default()
        };
        assert_eq!(escape_action(state), EscapeAction::CloseSettings);
    }
}

#[cfg(test)]
mod scale_tests {
    use super::scale_duration;
    use std::time::Duration;

    #[test]
    fn scaling_clamps_and_ignores_non_finite_fractions() {
        let total = Duration::from_secs(200);
        assert_eq!(scale_duration(total, 0.5), Duration::from_secs(100));
        assert_eq!(scale_duration(total, 2.0), total);
        assert_eq!(scale_duration(total, -1.0), Duration::ZERO);
        assert_eq!(scale_duration(total, f32::NAN), Duration::ZERO);
        assert_eq!(scale_duration(total, f32::INFINITY), Duration::ZERO);
    }
}

#[cfg(test)]
mod menu_tests {
    use super::{count_by_folder, folder_hints, sort_tracks, SortMode};
    use crate::media::Track;
    use std::path::PathBuf;

    #[test]
    fn folder_hints_name_the_nearest_differing_parent_of_repeated_names() {
        let hints =
            |folders: &[&str]| folder_hints(&folders.iter().map(PathBuf::from).collect::<Vec<_>>());
        let some = |hint: &str| Some(hint.to_string());
        assert_eq!(
            hints(&[
                r"C:\Users\me\Music",
                r"C:\Users\me\Downloads\Music",
                r"C:\Albums"
            ]),
            [some("me"), some("Downloads"), None]
        );
        assert_eq!(
            hints(&["/home/me/Music", "/mnt/disk/Music"]),
            [some("me"), some("disk")]
        );
        // Only the drive tells these apart.
        assert_eq!(
            hints(&[r"C:\Media\Music", r"D:\Media\Music"]),
            [some("C:"), some("D:")]
        );
        // No single parent is enough for the first of these.
        assert_eq!(
            hints(&["/a/p/Music", "/a/q/Music", "/b/p/Music"]),
            [some("a/p"), some("q"), some("b")]
        );
    }

    #[test]
    fn recently_played_order_lists_history_first_then_the_rest_by_title() {
        let track = |title: &str| Track {
            path: format!("{title}.mp3").into(),
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            duration: Default::default(),
            artwork: None,
            artwork_image: None,
            year: None,
            added: None,
            search_key: Track::build_search_key(title, "", ""),
        };
        let tracks = [
            track("delta"),
            track("Bravo"),
            track("alpha"),
            track("charlie"),
        ];
        let history = [
            PathBuf::from("charlie.mp3"),
            PathBuf::from("gone.mp3"),
            PathBuf::from("delta.mp3"),
        ];
        let sorted = sort_tracks(
            SortMode::RecentlyPlayed,
            &tracks,
            &history,
            vec![0, 1, 2, 3, 9],
        );
        assert_eq!(sorted, [3, 0, 2, 1]);
    }

    #[test]
    fn folder_counts_follow_folder_order_and_match_whole_components() {
        let folders = vec![PathBuf::from("music"), PathBuf::from("album")];
        let paths = ["music/a.mp3", "music/live/b.mp3", "musical/c.mp3"];
        let counts = count_by_folder(folders, paths.iter().map(std::path::Path::new));
        assert_eq!(
            counts,
            [(PathBuf::from("music"), 2), (PathBuf::from("album"), 0)]
        );
    }
}
