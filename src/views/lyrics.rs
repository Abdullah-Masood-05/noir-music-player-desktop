//! The lyrics panel of the now playing page: the view state, the actions on
//! the model and the card that draws them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as MusicIcon;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::NoirPlayerModel;
use crate::lyrics::{self, Candidate, Lyrics, Outcome, Query};
use crate::views::ui::{
    dynamic_border, dynamic_card, dynamic_muted, dynamic_row_hover, dynamic_subtitle, dynamic_text,
    format_duration, red, red_a, smooth_scroll, white,
};

/// How far one press of a timing button moves the lyrics.
const OFFSET_STEP_MS: i32 = 500;
/// After the user scrolls, the lyrics stay where they put them for this long.
const MANUAL_SCROLL_PAUSE: Duration = Duration::from_secs(4);
/// How quickly the view settles on the current line: the time constant of the
/// ease, in seconds. Slower than the wheel's, since this is a glide not a flick.
const FOLLOW_EASE_SECONDS: f32 = 0.16;
/// New lyrics are aimed at again for this many frames; see [`Follow::settle`].
const SETTLE_FRAMES: u8 = 3;
/// The current line sits this far down the panel.
const FOLLOW_FRACTION: f32 = 1.0 / 3.0;

/// What the panel shows for the playing song.
#[derive(Clone)]
pub enum LyricsStatus {
    /// Nothing asked for yet: no song, or the panel has not been opened.
    Idle,
    Loading,
    Ready(Arc<Lyrics>),
    Instrumental,
    /// Every source answered and none has the song.
    NotFound,
    /// A source could not be reached; trying again may work.
    Unavailable,
}

/// The "search again" list.
#[derive(Clone)]
pub enum SearchStatus {
    Idle,
    Searching,
    Results(Vec<Candidate>),
    Empty,
    Failed,
}

pub struct LyricsPanel {
    pub status: LyricsStatus,
    /// The song the status is about; the target of every action here.
    query: Option<Query>,
    /// Which lookup the status is waiting on. A result for any other is for
    /// a song that has since changed, and is dropped.
    request: u64,
    cancel: Arc<AtomicBool>,
    /// The song's timing offset in milliseconds; positive shows lyrics sooner.
    pub offset_ms: i32,
    pub search_open: bool,
    pub search: SearchStatus,
    search_request: u64,
    scroll: ScrollHandle,
    follow: Follow,
}

/// Auto-scroll: where it is aiming, and whether the user took over.
#[derive(Default)]
struct Follow {
    /// The line the view last aimed at.
    aimed_at: Option<usize>,
    /// Work out a new target on the next frame.
    pending: bool,
    /// Jump instead of gliding: the first aim after new lyrics appear.
    jump: bool,
    /// Frames left in which to re-aim. The scroll handle still holds the
    /// previous lyrics' line positions until the new ones have been laid out.
    settle: u8,
    target: Option<f32>,
    /// The offset this code last wrote; a different one means the user moved it.
    last_set: f32,
    last_frame: Option<Instant>,
    paused_until: Option<Instant>,
}

impl Follow {
    fn reset(&mut self) {
        *self = Self {
            jump: true,
            pending: true,
            settle: SETTLE_FRAMES,
            ..Self::default()
        };
    }
}

impl LyricsPanel {
    pub fn new() -> Self {
        Self {
            status: LyricsStatus::Idle,
            query: None,
            request: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            offset_ms: 0,
            search_open: false,
            search: SearchStatus::Idle,
            search_request: 0,
            scroll: ScrollHandle::new(),
            follow: Follow::default(),
        }
    }

    /// Whether the status already belongs to `path`'s song.
    fn is_for(&self, path: &std::path::Path) -> bool {
        self.query.as_ref().is_some_and(|q| q.path == path)
            && !matches!(self.status, LyricsStatus::Idle)
    }

    fn show(&mut self, outcome: Outcome) {
        self.status = match outcome {
            Outcome::Found(lyrics) => LyricsStatus::Ready(Arc::new(lyrics)),
            Outcome::Instrumental => LyricsStatus::Instrumental,
            Outcome::NotFound => LyricsStatus::NotFound,
            Outcome::Unavailable => LyricsStatus::Unavailable,
        };
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.follow.reset();
    }

    /// Stops a lookup in flight and starts a new request number.
    fn begin_request(&mut self) -> (u64, Arc<AtomicBool>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.request += 1;
        (self.request, self.cancel.clone())
    }
}

impl Default for LyricsPanel {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Actions

impl NoirPlayerModel {
    /// Looks up the playing song's lyrics in the background, once per song.
    /// Called when the song changes and when the panel opens; does nothing
    /// while the panel already holds that song's lyrics.
    pub fn refresh_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.now_playing().map(Query::from_track) else {
            self.lyrics.cancel.store(true, Ordering::Relaxed);
            self.lyrics.status = LyricsStatus::Idle;
            self.lyrics.query = None;
            self.lyrics.search_open = false;
            return;
        };
        if self.lyrics.is_for(&query.path) {
            return;
        }
        self.lyrics.offset_ms = 0;
        self.lyrics.search_open = false;
        self.lyrics.search = SearchStatus::Idle;
        self.start_lyrics_lookup(query, false, cx);
    }

    /// Looks the song up again from scratch, dropping what was cached for it
    /// and any lyrics the user picked.
    pub fn retry_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.now_playing().map(Query::from_track) else {
            return;
        };
        self.lyrics.search_open = false;
        self.start_lyrics_lookup(query, true, cx);
    }

    fn start_lyrics_lookup(&mut self, query: Query, forget: bool, cx: &mut Context<Self>) {
        let (request, cancel) = self.lyrics.begin_request();
        self.lyrics.status = LyricsStatus::Loading;
        self.lyrics.query = Some(query.clone());
        let online = self.store.online_lyrics;
        cx.spawn(async move |this, cx| {
            let lookup = query.clone();
            let (outcome, offset) = cx
                .background_executor()
                .spawn(async move {
                    if forget {
                        lyrics::forget(&lookup);
                    }
                    (
                        lyrics::resolve(&lookup, online, &cancel),
                        lyrics::offset(&lookup),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics.request == request {
                    this.lyrics.offset_ms = offset;
                    this.lyrics.show(outcome);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Moves the song's lyrics `delta_ms` sooner (positive) or later, and
    /// remembers it for the song.
    pub fn nudge_lyrics_offset(&mut self, delta_ms: i32, cx: &mut Context<Self>) {
        let next =
            (self.lyrics.offset_ms + delta_ms).clamp(-lyrics::MAX_OFFSET_MS, lyrics::MAX_OFFSET_MS);
        self.set_lyrics_offset(next, cx);
    }

    pub fn set_lyrics_offset(&mut self, milliseconds: i32, cx: &mut Context<Self>) {
        let Some(query) = self.lyrics.query.clone() else {
            return;
        };
        self.lyrics.offset_ms = milliseconds;
        self.lyrics.follow.pending = true;
        cx.background_executor()
            .spawn(async move { lyrics::save_offset(&query, milliseconds) })
            .detach();
        cx.notify();
    }

    /// Seeks to the time of lyric line `index`, allowing for the offset.
    pub fn seek_lyric_line(&mut self, index: usize, cx: &mut Context<Self>) {
        let LyricsStatus::Ready(lyrics) = &self.lyrics.status else {
            return;
        };
        let Some(target) = lyrics.start_position(index, self.lyrics.offset_ms) else {
            return;
        };
        if let Err(error) = self.player.seek(target) {
            self.error = Some(format!("{error:#}"));
        }
        // The click is the user's choice of where to look: follow again now.
        self.lyrics.follow.paused_until = None;
        self.lyrics.follow.pending = true;
        cx.notify();
    }

    /// Opens or closes the "search again" box, filled in with the song.
    pub fn toggle_lyrics_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics.search_open {
            self.close_lyrics_search(window, cx);
            return;
        }
        let Some(query) = self.lyrics.query.clone() else {
            return;
        };
        self.lyrics.search_open = true;
        let text = lyrics::suggested_search(&query);
        self.lyrics_search
            .update(cx, |input, cx| input.set_value(text, window, cx));
        let input = self.lyrics_search.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.search_lyrics(cx);
        cx.notify();
    }

    pub fn close_lyrics_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lyrics.search_open = false;
        self.lyrics.search_request += 1;
        self.lyrics.search = SearchStatus::Idle;
        window.focus(&self.root_focus_handle, cx);
        cx.notify();
    }

    /// Searches LRCLIB for what is in the box.
    pub fn search_lyrics(&mut self, cx: &mut Context<Self>) {
        let text = self.lyrics_search.read(cx).value().to_string();
        self.lyrics.search_request += 1;
        let request = self.lyrics.search_request;
        if text.trim().is_empty() {
            self.lyrics.search = SearchStatus::Idle;
            cx.notify();
            return;
        }
        self.lyrics.search = SearchStatus::Searching;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { lyrics::search(&text, &AtomicBool::new(false)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics.search_request == request {
                    this.lyrics.search = match result {
                        Ok(list) if list.is_empty() => SearchStatus::Empty,
                        Ok(list) => SearchStatus::Results(list),
                        Err(_) => SearchStatus::Failed,
                    };
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Uses a search result as the song's lyrics, now and from then on.
    pub fn choose_lyrics_candidate(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SearchStatus::Results(list) = &self.lyrics.search else {
            return;
        };
        let (Some(candidate), Some(query)) = (list.get(index).cloned(), self.lyrics.query.clone())
        else {
            return;
        };
        self.lyrics.begin_request();
        self.lyrics.show(candidate.outcome());
        self.close_lyrics_search(window, cx);
        cx.background_executor()
            .spawn(async move { lyrics::choose_candidate(&query, &candidate) })
            .detach();
    }

    /// Says the song has no lyrics, and keeps saying so.
    pub fn mark_no_lyrics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self.lyrics.query.clone() else {
            return;
        };
        self.lyrics.begin_request();
        self.lyrics.show(Outcome::NotFound);
        self.close_lyrics_search(window, cx);
        cx.background_executor()
            .spawn(async move { lyrics::mark_no_lyrics(&query) })
            .detach();
    }

    /// Whether the search box has the keyboard.
    pub fn lyrics_search_focused(&self, window: &Window, cx: &App) -> bool {
        self.lyrics_search
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }
}

// ---------------------------------------------------------------------------
// Auto-scroll

fn clamp_offset(offset: f32, max: f32) -> f32 {
    offset.clamp(-max.max(0.0), 0.0)
}

/// Moves `current` toward `target` by an amount that depends on the time
/// passed and not on the frame rate; lands exactly when close.
fn approach(current: f32, target: f32, elapsed: f32) -> f32 {
    let next =
        current + (target - current) * (1.0 - (-elapsed.max(0.0) / FOLLOW_EASE_SECONDS).exp());
    if (target - next).abs() < 0.5 {
        target
    } else {
        next
    }
}

/// The scroll offset that puts the middle of child `index` a third of the way
/// down the viewport, or `None` until that child has been laid out.
fn follow_target(handle: &ScrollHandle, index: usize) -> Option<f32> {
    let child = handle.bounds_for_item(index)?;
    let view = handle.bounds();
    let height = f32::from(view.size.height);
    if height <= 0.0 {
        return None;
    }
    let middle = f32::from(child.origin.y - view.origin.y) + f32::from(child.size.height) / 2.0;
    Some(clamp_offset(
        -(middle - height * FOLLOW_FRACTION),
        f32::from(handle.max_offset().y),
    ))
}

/// Keeps the current line where it belongs, once per frame: notices when the
/// user took the scroll, waits out the pause and glides after each new line.
fn drive_scroll(panel: &mut LyricsPanel, current: Option<usize>, window: &mut Window, cx: &App) {
    let now = Instant::now();
    let handle = panel.scroll.clone();
    let follow = &mut panel.follow;
    let actual = f32::from(handle.offset().y);

    if (actual - follow.last_set).abs() > 1.0 {
        // Not our write: the wheel, a drag of the scrollbar or a resize.
        follow.paused_until = Some(now + MANUAL_SCROLL_PAUSE);
        follow.target = None;
        follow.last_set = actual;
    }
    if let Some(until) = follow.paused_until {
        if now < until {
            // Wake up when the pause ends even if nothing else redraws.
            window.request_animation_frame();
            return;
        }
        follow.paused_until = None;
        follow.pending = true;
    }
    if follow.aimed_at != current {
        follow.aimed_at = current;
        follow.pending = true;
    }
    if follow.settle > 0 {
        follow.settle -= 1;
        follow.pending = true;
        follow.jump = true;
        window.request_animation_frame();
    }
    if follow.pending {
        match current {
            Some(index) => match follow_target(&handle, index) {
                Some(target) => {
                    follow.pending = false;
                    follow.target = Some(target);
                }
                // Not laid out yet; try again next frame.
                None => window.request_animation_frame(),
            },
            None => {
                follow.pending = false;
                follow.target = Some(0.0);
            }
        }
    }
    let Some(target) = follow.target else {
        follow.last_frame = None;
        return;
    };
    let max = f32::from(handle.max_offset().y);
    let target = clamp_offset(target, max);
    let elapsed = follow
        .last_frame
        .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
    let next = if follow.jump || cx.reduce_motion() {
        target
    } else {
        clamp_offset(approach(actual, target, elapsed), max)
    };
    if next != actual {
        handle.set_offset(point(px(0.0), px(next)));
    }
    follow.last_set = next;
    follow.last_frame = Some(now);
    follow.jump = follow.jump && follow.pending;
    if next == target {
        follow.target = None;
        follow.last_frame = None;
    } else {
        window.request_animation_frame();
    }
}

// ---------------------------------------------------------------------------
// The card

pub fn lyrics_card(
    model: &mut NoirPlayerModel,
    is_light: bool,
    window: &mut Window,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let body = if model.lyrics.search_open {
        search_body(model, is_light, cx)
    } else {
        match model.lyrics.status.clone() {
            LyricsStatus::Idle => message("Play a song to see its lyrics.", None, is_light),
            LyricsStatus::Loading => message("Searching for lyrics\u{2026}", None, is_light),
            LyricsStatus::Instrumental => {
                message("Instrumental", Some("This song has no words."), is_light)
            }
            LyricsStatus::NotFound => not_found(model.store.online_lyrics, is_light, cx),
            LyricsStatus::Unavailable => unavailable(is_light, cx),
            LyricsStatus::Ready(lyrics) if lyrics.synced => {
                synced_body(model, &lyrics, is_light, window, cx)
            }
            LyricsStatus::Ready(lyrics) => plain_body(&lyrics, is_light),
        }
    };
    let ready = match &model.lyrics.status {
        LyricsStatus::Ready(lyrics) if !model.lyrics.search_open => Some(lyrics.clone()),
        _ => None,
    };

    v_flex()
        .w_full()
        .flex_1()
        .min_h_0()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded_lg()
        .bg(if is_light {
            dynamic_card(is_light)
        } else {
            white(0.05)
        })
        .border_1()
        .border_color(dynamic_border(is_light))
        .child(card_header(model, is_light, cx))
        .when_some(ready.clone().filter(|l| l.synced), |d, _| {
            d.child(timing_row(model.lyrics.offset_ms, is_light, cx))
        })
        .child(body)
        .when_some(ready, |d, lyrics| {
            d.child(
                div()
                    .px(px(4.0))
                    .text_xs()
                    .text_color(dynamic_muted(is_light))
                    .child(lyrics.attribution()),
            )
        })
}

fn card_header(model: &NoirPlayerModel, is_light: bool, cx: &mut Context<NoirPlayerModel>) -> Div {
    let searching = model.lyrics.search_open;
    let has_song = model.lyrics.query.is_some();
    h_flex()
        .items_center()
        .justify_between()
        .px(px(4.0))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(dynamic_text(is_light))
                .child(if searching { "Search lyrics" } else { "Lyrics" }),
        )
        .when(has_song, |d| {
            d.child(
                Button::new("lyrics-search-toggle")
                    .ghost()
                    .small()
                    .icon(if searching {
                        MusicIcon::X
                    } else {
                        MusicIcon::Search
                    })
                    .tooltip(if searching {
                        "Close search"
                    } else {
                        "Search again"
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_lyrics_search(window, cx)),
                    ),
            )
        })
}

fn format_offset(offset_ms: i32) -> String {
    let seconds = f64::from(offset_ms) / 1000.0;
    if offset_ms == 0 {
        "0.0s".to_owned()
    } else {
        format!("{seconds:+.1}s")
    }
}

fn timing_row(offset_ms: i32, is_light: bool, cx: &mut Context<NoirPlayerModel>) -> Div {
    h_flex()
        .items_center()
        .justify_between()
        .px(px(4.0))
        .child(
            div()
                .text_xs()
                .text_color(dynamic_muted(is_light))
                .child("Timing"),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    Button::new("lyrics-later")
                        .ghost()
                        .xsmall()
                        .label("\u{2212}0.5s")
                        .tooltip("Show lyrics later")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.nudge_lyrics_offset(-OFFSET_STEP_MS, cx)
                        })),
                )
                .child(
                    Button::new("lyrics-offset-reset")
                        .ghost()
                        .xsmall()
                        .label(format_offset(offset_ms))
                        .tooltip("Reset timing")
                        .disabled(offset_ms == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.set_lyrics_offset(0, cx))),
                )
                .child(
                    Button::new("lyrics-sooner")
                        .ghost()
                        .xsmall()
                        .label("+0.5s")
                        .tooltip("Show lyrics sooner")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.nudge_lyrics_offset(OFFSET_STEP_MS, cx)
                        })),
                ),
        )
}

/// A centred note, optionally with a second muted line.
fn message(title: &str, detail: Option<&str>, is_light: bool) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .px(px(8.0))
        .text_center()
        .child(
            div()
                .text_sm()
                .text_color(dynamic_subtitle(is_light))
                .child(title.to_owned()),
        )
        .when_some(detail, |d, detail| {
            d.child(
                div()
                    .text_xs()
                    .text_color(dynamic_muted(is_light))
                    .child(detail.to_owned()),
            )
        })
        .into_any_element()
}

fn not_found(online: bool, is_light: bool, cx: &mut Context<NoirPlayerModel>) -> AnyElement {
    let detail = if online {
        "Nothing on LRCLIB or YouTube Music matches this song."
    } else {
        "Online lyrics are off. Turn them on in Settings, or search yourself."
    };
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(message("No lyrics found", Some(detail), is_light))
        .child(
            Button::new("lyrics-search-again")
                .small()
                .outline()
                .label("Search again")
                .on_click(cx.listener(|this, _, window, cx| this.toggle_lyrics_search(window, cx))),
        )
        .into_any_element()
}

fn unavailable(is_light: bool, cx: &mut Context<NoirPlayerModel>) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(message(
            "Couldn't reach the lyrics services",
            Some("Check your connection and try again."),
            is_light,
        ))
        .child(
            Button::new("lyrics-try-again")
                .small()
                .outline()
                .label("Try again")
                .on_click(cx.listener(|this, _, _, cx| this.retry_lyrics(cx))),
        )
        .into_any_element()
}

fn plain_body(lyrics: &Lyrics, is_light: bool) -> AnyElement {
    smooth_scroll(
        "player-lyrics-scroll",
        v_flex()
            .px(px(4.0))
            .py(px(4.0))
            .text_sm()
            .line_height(px(22.0))
            .text_color(dynamic_subtitle(is_light))
            .children(lyrics.lines.iter().map(|line| {
                if line.text.is_empty() {
                    div().h(px(12.0))
                } else {
                    div().child(line.text.clone())
                }
            })),
    )
    .into_any_element()
}

fn synced_body(
    model: &mut NoirPlayerModel,
    lyrics: &Arc<Lyrics>,
    is_light: bool,
    window: &mut Window,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let current = lyrics.current_line(model.player.position(), model.lyrics.offset_ms);
    drive_scroll(&mut model.lyrics, current, window, cx);
    let handle = model.lyrics.scroll.clone();

    let lines = lyrics.lines.iter().enumerate().map(|(index, line)| {
        let is_current = current == Some(index);
        div()
            .id(("lyrics-line", index))
            .w_full()
            .px(px(8.0))
            .py(px(5.0))
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .line_height(px(22.0))
            .when(is_current, |d| {
                d.font_weight(FontWeight::SEMIBOLD).text_color(red())
            })
            .when(!is_current, |d| {
                d.text_color(dynamic_subtitle(is_light)).opacity(0.6)
            })
            .hover(move |s| s.bg(dynamic_row_hover(is_light)))
            .on_click(cx.listener(move |this, _, _, cx| this.seek_lyric_line(index, cx)))
            .child(if line.text.is_empty() {
                "\u{266a}".to_owned()
            } else {
                line.text.clone()
            })
    });

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(
            div()
                .id("player-lyrics-viewport")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&handle)
                // Room above and below, so the first and last lines can
                // reach the one-third mark.
                .py(px(60.0))
                .children(lines),
        )
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(&handle)
                    .id("player-lyrics-scrollbar")
                    .viewport_from_layout(),
            ),
        )
        .into_any_element()
}

fn search_body(
    model: &NoirPlayerModel,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let results = match model.lyrics.search.clone() {
        SearchStatus::Idle => message("Type artist - title, then press Enter.", None, is_light),
        SearchStatus::Searching => message("Searching\u{2026}", None, is_light),
        SearchStatus::Empty => message("No matches", Some("Try fewer words."), is_light),
        SearchStatus::Failed => message(
            "Couldn't reach LRCLIB",
            Some("Check your connection and press Enter to retry."),
            is_light,
        ),
        SearchStatus::Results(list) => smooth_scroll(
            "player-lyrics-results",
            v_flex().gap(px(2.0)).children(
                list.iter()
                    .enumerate()
                    .map(|(index, candidate)| candidate_row(index, candidate, is_light, cx)),
            ),
        )
        .into_any_element(),
    };

    v_flex()
        .flex_1()
        .min_h_0()
        .gap(px(8.0))
        .child(Input::new(&model.lyrics_search).small().cleanable(true))
        .child(results)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("lyrics-none")
                        .ghost()
                        .xsmall()
                        .label("Not this song")
                        .tooltip("Show no lyrics for this song")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.mark_no_lyrics(window, cx)),
                        ),
                )
                .child(
                    Button::new("lyrics-automatic")
                        .ghost()
                        .xsmall()
                        .label("Use automatic")
                        .tooltip("Forget this choice and look the song up again")
                        .on_click(cx.listener(|this, _, _, cx| this.retry_lyrics(cx))),
                ),
        )
        .into_any_element()
}

fn candidate_row(
    index: usize,
    candidate: &Candidate,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> Stateful<Div> {
    let synced = candidate.badge() == "Synced";
    let detail = match candidate.duration {
        Some(duration) => format!("{} \u{b7} {}", candidate.artist, format_duration(duration)),
        None => candidate.artist.clone(),
    };
    h_flex()
        .id(("lyrics-candidate", index))
        .w_full()
        .items_center()
        .gap(px(8.0))
        .p(px(6.0))
        .rounded_md()
        .cursor_pointer()
        .hover(move |s| s.bg(dynamic_row_hover(is_light)))
        .on_click(
            cx.listener(move |this, _, window, cx| this.choose_lyrics_candidate(index, window, cx)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(dynamic_text(is_light))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(candidate.title.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(dynamic_subtitle(is_light))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(detail),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .px(px(6.0))
                .py(px(2.0))
                .rounded_full()
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .when(synced, |d| d.bg(red_a(0.16)).text_color(red()))
                .when(!synced, |d| {
                    d.bg(if is_light {
                        dynamic_row_hover(true)
                    } else {
                        white(0.08)
                    })
                    .text_color(dynamic_subtitle(is_light))
                })
                .child(candidate.badge()),
        )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use super::{approach, clamp_offset, format_offset, LyricsPanel, LyricsStatus, Outcome};

    #[test]
    fn offsets_are_shown_with_a_sign() {
        assert_eq!(format_offset(0), "0.0s");
        assert_eq!(format_offset(500), "+0.5s");
        assert_eq!(format_offset(-1500), "-1.5s");
        assert_eq!(format_offset(30_000), "+30.0s");
    }

    #[test]
    fn the_ease_is_frame_rate_independent_and_settles_exactly() {
        let once = approach(0.0, -100.0, 0.032);
        let twice = approach(approach(0.0, -100.0, 0.016), -100.0, 0.016);
        assert!((once - twice).abs() < 0.01);
        assert!(once < 0.0 && once > -100.0);
        assert_eq!(approach(-99.8, -100.0, 0.016), -100.0);
        assert_eq!(approach(0.0, -100.0, 60.0), -100.0);
        assert_eq!(approach(-10.0, -10.0, 0.0), -10.0);
    }

    #[test]
    fn scroll_offsets_stay_inside_the_content() {
        assert_eq!(clamp_offset(10.0, 100.0), 0.0);
        assert_eq!(clamp_offset(-500.0, 100.0), -100.0);
        assert_eq!(clamp_offset(-5.0, -3.0), 0.0);
    }

    #[test]
    fn a_stale_lookup_is_told_apart_by_its_request_number() {
        let mut panel = LyricsPanel::new();
        let (first, first_cancel) = panel.begin_request();
        let (second, _) = panel.begin_request();
        assert_ne!(first, second);
        assert_eq!(panel.request, second);
        // Starting the second one stopped the first.
        assert!(first_cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn showing_lyrics_resets_the_scroll() {
        let mut panel = LyricsPanel::new();
        panel.follow.aimed_at = Some(4);
        panel.follow.paused_until = Some(Instant::now());
        panel.show(Outcome::Instrumental);
        assert!(matches!(panel.status, LyricsStatus::Instrumental));
        assert_eq!(panel.follow.aimed_at, None);
        assert!(panel.follow.jump && panel.follow.pending);
        assert!(panel.follow.paused_until.is_none());
    }
}
