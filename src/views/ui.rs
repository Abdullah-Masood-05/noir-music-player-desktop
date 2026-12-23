use std::time::Duration;

use gpui_kit::assets::IconName as MusicIcon;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Sizable, Theme, ThemeMode};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::NoirPlayerModel;
use crate::widgets::queue_panel::{QUEUE_HANDLE_WIDTH, QUEUE_WIDTH};
use crate::widgets::sidebar::SIDEBAR_WIDTH;

#[path = "motion.rs"]
pub mod motion;

#[allow(unused_imports)]
pub use motion::{
    backdrop_transition, bubble_pop_item, bubbly_pop, bubbly_spring, menu_transition,
    modal_transition, smooth_scroll, tab_transition,
};

pub const RED: u32 = 0xE53935;
pub const BG: u32 = 0x0A0A0C;
pub const SURFACE: u32 = 0x17171C;

/// Left rail behind the navigation.
pub const SIDEBAR_BG: u32 = 0x0C0C0F;
/// Docked panels such as the queue rail.
pub const PANEL_BG: u32 = 0x0D0D11;
/// Raised cards inside a view.
pub const CARD_BG: u32 = 0x151519;

pub const LIGHT_SIDEBAR_BG: u32 = 0xFFFFFF;
pub const LIGHT_PANEL_BG: u32 = 0xFFFFFF;
pub const LIGHT_CARD_BG: u32 = 0xFFFFFF;

pub const LIGHT_BG: u32 = 0xFAFAFA;
pub const LIGHT_SURFACE: u32 = 0xFFFFFF;
pub const LIGHT_FOREGROUND: u32 = 0x1A1A1A;
pub const LIGHT_MUTED: u32 = 0x757575;
pub const LIGHT_BORDER: u32 = 0xE4E4E7;

// Menus are tinted like the title bar, a step lifted from the page. Their red
// text is lighter (dark) or deeper (light) than `RED` to stay legible on it.
const MENU_BG: u32 = 0x241113;
const MENU_EDGE: u32 = 0x442226;
const MENU_ACCENT: u32 = 0xFF5A55;
const LIGHT_MENU_BG: u32 = 0xFFF3F2;
const LIGHT_MENU_EDGE: u32 = 0xF0D3D3;
const LIGHT_MENU_ACCENT: u32 = 0xC62828;

pub fn apply_theme(mode: &str, cx: &mut App) {
    let is_light = mode.eq_ignore_ascii_case("light");
    if is_light {
        Theme::change(ThemeMode::Light, None, cx);
        let theme = Theme::global_mut(cx);
        theme.primary = rgb(0xE53935).into();
        theme.primary_foreground = rgb(0xFFFFFF).into();
        theme.background = rgb(LIGHT_BG).into();
        theme.foreground = rgb(LIGHT_FOREGROUND).into();
        theme.popover = rgb(LIGHT_SURFACE).into();
        theme.secondary = rgb(0xF0F1F3).into();
        theme.muted = rgb(0xF4F4F5).into();
        theme.muted_foreground = rgb(LIGHT_MUTED).into();
        theme.border = rgb(LIGHT_BORDER).into();
    } else {
        Theme::change(ThemeMode::Dark, None, cx);
        let theme = Theme::global_mut(cx);
        theme.primary = rgb(0xE53935).into();
        theme.primary_foreground = rgb(0xFFFFFF).into();
        theme.background = rgb(BG).into();
        theme.foreground = rgb(0xFFFFFF).into();
        theme.popover = rgb(SURFACE).into();
        theme.secondary = rgb(SURFACE).into();
        theme.muted = rgb(SURFACE).into();
        theme.muted_foreground = rgb(0xFFFFFF).alpha(0.55).into();
        theme.border = rgb(0x2A2A2A).into();
    }
    // Hover, not the OS-synced default: under Windows' auto-hide setting the
    // default is `Scrolling`, whose faded scrollbar cannot be brought back by
    // hovering it. Set on every theme switch so it holds whatever ran before.
    Theme::set_scrollbar_mode(ScrollbarMode::Hover, cx);
    Theme::sync_base(cx);
}

pub fn red() -> Hsla {
    rgb(RED).into()
}

pub fn red_a(a: f32) -> Hsla {
    let mut c: Hsla = rgb(RED).into();
    c.a = a;
    c
}

pub fn white(a: f32) -> Hsla {
    let mut c: Hsla = rgb(0xFFFFFF).into();
    c.a = a;
    c
}

pub fn bg_color() -> Hsla {
    rgb(BG).into()
}

pub fn dynamic_bg(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_BG).into()
    } else {
        rgb(BG).into()
    }
}

pub fn dynamic_surface(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_SURFACE).into()
    } else {
        rgb(SURFACE).into()
    }
}

pub fn dynamic_text(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_FOREGROUND).into()
    } else {
        rgb(0xFFFFFF).into()
    }
}

pub fn dynamic_subtitle(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_MUTED).into()
    } else {
        white(0.70)
    }
}

pub fn dynamic_muted(is_light: bool) -> Hsla {
    if is_light {
        rgb(0x8E8E93).into()
    } else {
        white(0.55)
    }
}

pub fn dynamic_border(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_BORDER).into()
    } else {
        rgb(0x2A2A2A).into()
    }
}

pub fn dynamic_hover(is_light: bool) -> Hsla {
    if is_light {
        rgb(0xF0F1F3).into()
    } else {
        rgb(SURFACE).into()
    }
}

/// Background of the left navigation rail.
pub fn dynamic_sidebar(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_SIDEBAR_BG).into()
    } else {
        rgb(SIDEBAR_BG).into()
    }
}

/// Background of a docked panel, such as the queue rail.
pub fn dynamic_panel(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_PANEL_BG).into()
    } else {
        rgb(PANEL_BG).into()
    }
}

/// Background of a raised card inside a view.
pub fn dynamic_card(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_CARD_BG).into()
    } else {
        rgb(CARD_BG).into()
    }
}

/// Shell of a modal: the panel colour with a little of the dimmed app
/// showing through, so a dialog sits in the window rather than on top of it.
pub fn dynamic_modal_surface(is_light: bool) -> Hsla {
    if is_light {
        rgb(LIGHT_PANEL_BG).alpha(0.97).into()
    } else {
        rgb(PANEL_BG).alpha(0.90).into()
    }
}

/// A raised surface inside a modal or panel, tinted from whatever is behind
/// it rather than painted as its own opaque block.
pub fn dynamic_inner_surface(is_light: bool) -> Hsla {
    if is_light {
        hsla(0.0, 0.0, 0.0, 0.04)
    } else {
        white(0.05)
    }
}

/// A restrained hover tint for dense list rows.
pub fn dynamic_row_hover(is_light: bool) -> Hsla {
    if is_light {
        hsla(0.0, 0.0, 0.0, 0.04)
    } else {
        white(0.05)
    }
}

/// A hairline that separates rows and sections.
pub fn dynamic_divider(is_light: bool) -> Hsla {
    if is_light {
        rgb(0xEDEDF0).into()
    } else {
        white(0.06)
    }
}

/// The crimson glow that washes the bottom of the navigation rail.
pub fn bottom_aura(is_light: bool) -> Div {
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(340.0))
        .bg(linear_gradient(
            0.0,
            linear_color_stop(red_a(if is_light { 0.10 } else { 0.16 }), 0.0),
            linear_color_stop(red_a(0.0), 1.0),
        ))
}

/// Deterministic 0..1 noise so decorative waveforms stay stable between frames.
fn noise(seed: u32) -> f32 {
    let mut value = seed.wrapping_mul(2_654_435_761);
    value ^= value >> 15;
    value = value.wrapping_mul(2_246_822_519);
    value ^= value >> 13;
    (value % 1000) as f32 / 1000.0
}

/// Height of one bar, as a fraction of the strip. `phase` runs 0..1 and
/// loops, which sends a wave travelling along the strip; `level` is the
/// current audio peak, so the strip grows and shrinks with the music.
fn bar_value(index: usize, bars: usize, phase: f32, level: f32) -> f32 {
    let position = index as f32 / bars.max(1) as f32;
    // Tallest in the middle, tapering to the ends.
    let envelope = (position * std::f32::consts::PI).sin().powf(0.65);
    let travelling = ((position * 6.0 - phase * std::f32::consts::TAU).sin() * 0.5 + 0.5) * 0.65;
    // A fixed per-bar offset keeps the strip from looking like a pure sine.
    let grain = noise(index as u32 * 7 + 13) * 0.35;
    (envelope * (travelling + grain) * level).clamp(0.04, 1.0)
}

/// A waveform strip. While a song plays the bars ripple and follow the audio
/// peak from `meter`; otherwise they hold a still, quieter shape and schedule
/// no frames.
pub fn waveform(
    id: &str,
    bars: usize,
    bar_width: f32,
    gap: f32,
    height: f32,
    playing: bool,
    meter: Option<crate::media::LevelMeter>,
) -> Div {
    // Half a second per cycle reads as movement without looking frantic, and
    // 30 frames a second is plenty for bars this small.
    const PERIOD: Duration = Duration::from_millis(1400);
    const MAX_FPS: f32 = 30.0;

    let strip = h_flex()
        .items_center()
        .gap(px(gap))
        .h(px(height))
        .flex_shrink_0();

    if !playing {
        // Resting state: a still waveform at a low level.
        return strip.children((0..bars).map(|index| {
            let value = bar_value(index, bars, 0.0, 0.45);
            bar(bar_width, height, value)
        }));
    }

    strip.children((0..bars).map(|index| {
        let meter = meter.clone();
        let base = bar_value(index, bars, 0.0, 0.7);
        // One SharedString per strip per frame; per-bar ids are cheap clones.
        let prefix = SharedString::from(id);
        bar(bar_width, height, base).with_animation(
            ElementId::from((prefix, index)),
            Animation::new(PERIOD).repeat_synced().with_max_fps(MAX_FPS),
            move |element, phase| {
                // Read the meter per frame so the bars track the audio, not
                // whatever the level happened to be when this was built.
                let level = meter
                    .as_ref()
                    .map(|meter| 0.35 + meter.level() * 0.85)
                    .unwrap_or(0.8);
                let value = bar_value(index, bars, phase, level);
                element
                    .h(px((height * value).max(2.0)))
                    .bg(red_a(0.25 + value * 0.55))
            },
        )
    }))
}

fn bar(bar_width: f32, height: f32, value: f32) -> Div {
    div()
        .w(px(bar_width))
        .h(px((height * value).max(2.0)))
        .rounded_full()
        .bg(red_a(0.25 + value * 0.55))
}

/// Red top wash: rich vibrant crimson in dark mode (matching the classic Noir design),
/// and a warmer, more vibrant crimson wash in light mode.
pub fn top_fade(is_light: bool) -> Div {
    let (start_color, end_color, height) = if is_light {
        (red_a(0.22), rgb(LIGHT_BG).alpha(0.0).into(), 155.0)
    } else {
        (red_a(0.25), bg_color(), 160.0)
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(height))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(start_color, 0.0),
            linear_color_stop(end_color, 1.0),
        ))
}

pub fn icon(kind: gpui_kit::assets::IconName) -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::new(kind)
}

pub fn icon_text(kind: gpui_kit::assets::IconName, size: f32) -> Div {
    div()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(kind).size(px(size * 0.66)))
}

/// Height of a pill button, and the width of an icon-only one.
pub const PILL_HEIGHT: f32 = 36.0;

/// Width left for the page between the sidebar and the queue rail.
pub fn pane_width(model: &NoirPlayerModel, window: &Window) -> f32 {
    let queue_width = if model.queue_open {
        QUEUE_WIDTH
    } else {
        QUEUE_HANDLE_WIDTH
    };
    f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - queue_width
}

/// The theme's line and fill colour: black on light, white on dark.
fn ink(is_light: bool, alpha: f32) -> Hsla {
    if is_light {
        hsla(0.0, 0.0, 0.0, alpha)
    } else {
        white(alpha)
    }
}

/// The page search field: a pill that matches the outlined buttons beside it,
/// with a leading icon, a clear button and a red edge while focused.
pub fn search_field(input: &Entity<InputState>, window: &Window, cx: &App) -> Input {
    let is_light = matches!(cx.theme().mode, ThemeMode::Light);
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    let field = Input::new(input)
        .prefix(
            div()
                .text_color(if focused {
                    red()
                } else {
                    dynamic_muted(is_light)
                })
                .child(icon_text(MusicIcon::Search, 18.0)),
        )
        .cleanable(true)
        // `Input::h` only sizes multi-line fields.
        .min_h(px(PILL_HEIGHT))
        .rounded(px(PILL_HEIGHT / 2.0))
        .pl(px(14.0))
        // The stock ring is neutral; the red border replaces it.
        .focus_bordered(false)
        .bg(ink(is_light, 0.036))
        .border_color(if focused { red() } else { ink(is_light, 0.18) });
    // Keeps the clear button off the curve. Only with text, so that an empty
    // field leaves the whole width to the placeholder.
    if input.read(cx).value().is_empty() {
        field
    } else {
        field.suffix(div().w(px(2.0)))
    }
}

/// How much a pill button asks for attention.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillTone {
    /// An outlined action.
    Outline,
    /// A secondary action, such as leaving for a website.
    Quiet,
    /// The choice that is currently showing.
    Selected,
    /// Filled red: hovered, or the job that is running.
    Filled,
}

/// Gives a button the app's pill look. `disabled` must match the button's own
/// disabled state: it keeps the label dimmed but readable. Padding is left to
/// the caller, so an icon-only button stays a true circle.
pub fn pill(button: Button, tone: PillTone, disabled: bool, cx: &App) -> Button {
    let is_light = matches!(cx.theme().mode, ThemeMode::Light);
    let ink = |alpha: f32| ink(is_light, alpha);
    let (line, hover, pressed, text) = match tone {
        PillTone::Outline => (ink(0.18), ink(0.07), ink(0.13), dynamic_text(is_light)),
        PillTone::Quiet => (ink(0.10), ink(0.06), ink(0.11), dynamic_subtitle(is_light)),
        PillTone::Selected => (
            red_a(0.70),
            red_a(0.22),
            red_a(0.30),
            dynamic_text(is_light),
        ),
        PillTone::Filled => (red(), red(), rgb(0xC62828).into(), white(1.0)),
    };
    let text = match tone {
        PillTone::Filled => text,
        _ if disabled => ink(0.38),
        _ => text,
    };
    let style = ButtonCustomVariant::new(cx)
        .color(line)
        .foreground(text)
        .hover(hover)
        .active(pressed);
    button
        .custom(style)
        // Small is the size whose label is `text_sm`, like the song titles.
        // Button sets it on its content, so `text_sm` here would be ignored.
        .small()
        .rounded(px(PILL_HEIGHT / 2.0))
        .h(px(PILL_HEIGHT))
        .font_weight(FontWeight::MEDIUM)
        .border_1()
        .border_color(line)
        .text_color(text)
        .map(|button| match tone {
            PillTone::Selected => button.bg(red_a(0.14)),
            PillTone::Filled => button.bg(red()),
            _ => button,
        })
}

/// An outlined pill that fills red under the pointer, and stays filled while
/// `running`. The hover is tracked here because a button's own hover style
/// cannot turn its label and icon white.
#[derive(IntoElement)]
pub struct AccentPill {
    id: ElementId,
    button: Button,
    disabled: bool,
    running: bool,
}

impl AccentPill {
    /// `button` carries the content and handlers; `id` keys the hover state.
    pub fn new(id: impl Into<ElementId>, button: Button) -> Self {
        Self {
            id: id.into(),
            button,
            disabled: false,
            running: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }
}

impl RenderOnce for AccentPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let tone = if self.running || (*hovered.read(cx) && !self.disabled) {
            PillTone::Filled
        } else {
            PillTone::Outline
        };
        // The wrapper tracks the pointer: a button with a tooltip already has
        // its one hover listener, and reports none while disabled.
        div()
            .id(self.id)
            .flex_shrink_0()
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *over;
                    cx.notify();
                })
            })
            .child(pill(self.button, tone, self.disabled, cx).disabled(self.disabled))
    }
}

/// The border and dividers of a menu.
fn menu_edge(is_light: bool) -> Hsla {
    rgb(if is_light { LIGHT_MENU_EDGE } else { MENU_EDGE }).into()
}

/// Secondary text on a menu.
pub fn menu_dim(is_light: bool) -> Hsla {
    ink(is_light, 0.62)
}

/// The surface every menu sits on: deep wine (warm blush in the light theme),
/// with a red-tinted edge and a quiet shadow.
pub fn menu_panel(is_light: bool) -> Div {
    v_flex()
        .p(px(6.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .bg(rgb(if is_light { LIGHT_MENU_BG } else { MENU_BG }))
        .border_1()
        .border_color(menu_edge(is_light))
        .shadow(vec![BoxShadow::new(
            px(0.0),
            px(6.0),
            hsla(0.0, 0.0, 0.0, if is_light { 0.10 } else { 0.40 }),
        )
        .blur_radius(px(16.0))])
}

/// The line between groups of menu entries.
pub fn menu_divider(is_light: bool) -> Div {
    div()
        .flex_shrink_0()
        .mx(px(10.0))
        .my(px(4.0))
        .h(px(1.0))
        .bg(menu_edge(is_light))
}

/// One menu row: an icon, a label, an optional short note after it, and a
/// check mark when it is the current choice. Hover and press tint the row red.
#[derive(IntoElement)]
pub struct MenuItem {
    button: Button,
    icon: MusicIcon,
    label: SharedString,
    hint: Option<SharedString>,
    trailing: Option<SharedString>,
    selected: bool,
    danger: bool,
    disabled: bool,
}

impl MenuItem {
    /// Not a tab stop unless `tab_stop` says so.
    pub fn new(id: impl Into<ElementId>, icon: MusicIcon, label: impl Into<SharedString>) -> Self {
        Self {
            button: Button::new(id).tab_stop(false),
            icon,
            label: label.into(),
            hint: None,
            trailing: None,
            selected: false,
            danger: false,
            disabled: false,
        }
    }

    /// A dimmed word that tells apart two entries with the same label.
    pub fn hint(mut self, hint: Option<String>) -> Self {
        self.hint = hint.map(SharedString::from);
        self
    }

    /// A note after the label. It stays whole when the label is truncated.
    pub fn trailing(mut self, trailing: impl Into<SharedString>) -> Self {
        self.trailing = Some(trailing.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Marks an entry that deletes or removes something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.button = self.button.tab_stop(tab_stop);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.button = self.button.on_click(handler);
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_light = matches!(cx.theme().mode, ThemeMode::Light);
        let text = if self.disabled {
            ink(is_light, 0.45)
        } else if self.selected || self.danger {
            rgb(if is_light {
                LIGHT_MENU_ACCENT
            } else {
                MENU_ACCENT
            })
            .into()
        } else {
            dynamic_text(is_light)
        };
        let (hover, pressed) = if is_light {
            (red_a(0.08), red_a(0.14))
        } else {
            (red_a(0.14), red_a(0.22))
        };
        let style = ButtonCustomVariant::new(cx)
            .color(transparent_black())
            .foreground(text)
            .hover(hover)
            .active(pressed);
        let spoken = [
            Some(&self.label),
            self.hint.as_ref(),
            self.trailing.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(SharedString::as_ref)
        .collect::<Vec<_>>()
        .join(" ");
        self.button
            .custom(style)
            .accessibility_label(spoken)
            .w_full()
            .h(px(40.0))
            .flex_shrink_0()
            .px(px(12.0))
            .rounded(px(5.0))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.0))
                    .text_sm()
                    // The button sets a line height of 1, which clips descenders.
                    .line_height(relative(1.5))
                    .text_color(text)
                    .child(icon_text(self.icon, 20.0).flex_shrink_0())
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.0))
                            .child(hinted_label(self.label, self.hint, menu_dim(is_light)))
                            .children(
                                self.trailing
                                    .map(|trailing| div().flex_shrink_0().child(trailing)),
                            ),
                    )
                    .when(self.selected, |row| {
                        row.child(icon_text(MusicIcon::Check, 20.0).flex_shrink_0())
                    }),
            )
            .disabled(self.disabled)
    }
}

/// How far a label with a hint may run before it truncates. A fixed width: a
/// share of the row would be taken from its content and cut short names too.
const HINTED_LABEL_MAX: f32 = 110.0;

/// A label that truncates, with its hint after it when it has one. The hint
/// gives way first, so a short name stays whole.
pub fn hinted_label(label: SharedString, hint: Option<SharedString>, dim: Hsla) -> Div {
    h_flex()
        .min_w_0()
        .gap(px(6.0))
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(hint.is_some(), |d| {
                    d.flex_shrink_0().max_w(px(HINTED_LABEL_MAX))
                })
                .child(label),
        )
        .children(hint.map(|hint| div().min_w_0().truncate().text_color(dim).child(hint)))
}

/// The YouTube mark, in its red.
pub fn youtube_mark() -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::default()
        .data(include_bytes!("icons/youtube.svg"))
        .text_color(rgb(0xFF0033))
}

/// The Last.fm mark, in its red.
pub fn lastfm_mark() -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::default()
        .data(include_bytes!("icons/lastfm.svg"))
        .text_color(rgb(0xE31B23))
}

/// Renders a cover that was decoded and scaled at scan time. Passing an
/// already-decoded image keeps its memory ours: an encoded `Image` goes into a
/// renderer cache that is never evicted.
pub fn img_from_image(image: std::sync::Arc<RenderImage>) -> Img {
    img(image)
}

pub fn format_duration(d: std::time::Duration) -> String {
    format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}
