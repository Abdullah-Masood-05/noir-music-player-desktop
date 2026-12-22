use gpui_kit::assets::IconName as MusicIcon;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::NoirPlayerModel;
use crate::views::ui::{
    dynamic_border, dynamic_subtitle, dynamic_surface, dynamic_text, icon_text, img_from_image,
    lastfm_mark, pill, red, red_a, top_fade, youtube_mark, AccentPill, PillTone, PILL_HEIGHT,
};
use crate::widgets::queue_panel::{QUEUE_HANDLE_WIDTH, QUEUE_WIDTH};
use crate::widgets::sidebar::SIDEBAR_WIDTH;

/// Width of the "Open on …" pill, the longest of a row's actions.
const LINK_WIDTH: f32 = 188.0;
/// Below this pane width the row actions show their icons only, which leaves
/// the song title room.
const COMPACT_BELOW: f32 = 750.0;

/// An action with an icon and label, or in a narrow pane the icon with the
/// label as its tooltip.
fn row_button(
    id: String,
    icon: impl Into<Icon>,
    label: &'static str,
    width: f32,
    compact: bool,
) -> Button {
    let button = Button::new(id).icon(icon.into());
    if compact {
        button
            .tooltip(label)
            .accessibility_label(label)
            .w(px(PILL_HEIGHT))
    } else {
        button.label(label).w(px(width))
    }
}

pub fn render_discover(
    model: &mut NoirPlayerModel,
    window: &Window,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let queue_width = if model.queue_open {
        QUEUE_WIDTH
    } else {
        QUEUE_HANDLE_WIDTH
    };
    let pane_width = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - queue_width;
    let compact = pane_width < COMPACT_BELOW;
    let is_light = matches!(cx.theme().mode, gpui_kit::component::ThemeMode::Light);
    let query = model.discover_search.read(cx).value();
    // Fallback: row ✕ is gone when the list isn't showing the running job's track, so the banner keeps a Cancel.
    let show_audio_cancel = model.discover_audio_busy()
        && !(!model.discover_loading
            && model.discover_error.is_none()
            && model
                .discover_tracks
                .iter()
                .any(|track| model.discover_jobs.is_for(track)));
    let content = if model.discover_loading {
        div()
            .p_4()
            .text_color(dynamic_subtitle(is_light))
            .child("Searching...")
            .into_any_element()
    } else if let Some(error) = &model.discover_error {
        div()
            .p_4()
            .w_full()
            .whitespace_normal()
            .text_color(red())
            .child(error.clone())
            .into_any_element()
    } else if model.discover_tracks.is_empty() {
        div()
            .p_4()
            .text_color(dynamic_subtitle(is_light))
            .child("No tracks found. Try another title or artist.")
            .into_any_element()
    } else {
        let thumbs: Vec<_> = model
            .discover_tracks
            .iter()
            .map(|track| model.discover_art.image(&crate::api::art_key(track)))
            .collect();
        v_flex()
            .gap_2()
            .children(model.discover_tracks.iter().enumerate().map(|(i, track)| {
                let play = track.clone();
                let download = track.clone();
                let busy = model.discover_audio_busy();
                h_flex()
                    .gap_3()
                    .p_3()
                    .rounded_xl()
                    .bg(dynamic_surface(is_light))
                    .when(is_light, |d| {
                        d.border_1().border_color(dynamic_border(is_light))
                    })
                    .items_center()
                    .child(match thumbs[i].clone() {
                        Some(image) => img_from_image(image)
                            .size(px(48.0))
                            .rounded_lg()
                            .flex_shrink_0()
                            .into_any_element(),
                        None => div()
                            .size(px(48.0))
                            .flex_shrink_0()
                            .rounded_lg()
                            .bg(red_a(0.12))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(red())
                            .child(icon_text(MusicIcon::Music4, 30.0))
                            .into_any_element(),
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(dynamic_text(is_light))
                                    .truncate()
                                    .child(track.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(dynamic_subtitle(is_light))
                                    .truncate()
                                    .child(track.artist.clone()),
                            ),
                    )
                    .when(model.discover_jobs.is_for(track), |row| {
                        row.child(pill(
                            Button::new(format!("discover-cancel-{i}"))
                                .icon(MusicIcon::X)
                                .tooltip("Cancel")
                                .w(px(PILL_HEIGHT))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_discover_audio(cx)),
                                ),
                            PillTone::Outline,
                            false,
                            cx,
                        ))
                    })
                    .child(
                        // Fixed widths keep the actions in columns down the list.
                        h_flex()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                AccentPill::new(
                                    ("discover-play-hover", i),
                                    row_button(
                                        format!("discover-play-{i}"),
                                        MusicIcon::Play,
                                        "Play",
                                        88.0,
                                        compact,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.discover_audio(play.clone(), false, cx);
                                        },
                                    )),
                                )
                                .disabled(busy)
                                .running(model.discover_jobs.is_for(track)),
                            )
                            .child(pill(
                                row_button(
                                    format!("discover-download-{i}"),
                                    MusicIcon::Download,
                                    "Download",
                                    138.0,
                                    compact,
                                )
                                .disabled(busy)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.discover_audio(download.clone(), true, cx);
                                    },
                                )),
                                PillTone::Outline,
                                busy,
                                cx,
                            ))
                            .child(
                                // An empty slot keeps the columns when a song has no link.
                                div()
                                    .w(px(if compact { PILL_HEIGHT } else { LINK_WIDTH }))
                                    .when_some(track.youtube_url(), |slot, url| {
                                        slot.child(pill(
                                            row_button(
                                                format!("discover-open-{i}"),
                                                youtube_mark(),
                                                "Open on YouTube",
                                                LINK_WIDTH,
                                                compact,
                                            )
                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                            PillTone::Quiet,
                                            false,
                                            cx,
                                        ))
                                    })
                                    .when_some(
                                        track.url.clone().filter(|_| track.youtube_id().is_none()),
                                        |slot, url| {
                                            slot.child(pill(
                                                row_button(
                                                    format!("discover-open-{i}"),
                                                    lastfm_mark(),
                                                    "Open on Last.fm",
                                                    LINK_WIDTH,
                                                    compact,
                                                )
                                                .on_click(move |_, _, cx| {
                                                    if crate::api::safe_track_url(&url) {
                                                        cx.open_url(&url);
                                                    }
                                                }),
                                                PillTone::Quiet,
                                                false,
                                                cx,
                                            ))
                                        },
                                    ),
                            ),
                    )
            }))
            .into_any_element()
    };
    v_flex()
        .size_full()
        .relative()
        .child(top_fade(is_light))
        .child(
            v_flex()
                .size_full()
                .relative()
                .child(
                    h_flex()
                        .w_full()
                        .h(px(78.0))
                        .px(px(24.0))
                        .flex_shrink_0()
                        .items_center()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(dynamic_text(is_light))
                                .child("Discover"),
                        ),
                )
                .child(
                    h_flex()
                        .p_3()
                        .gap_2()
                        .items_center()
                        .flex_shrink_0()
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&model.discover_search)
                                    .cleanable(true)
                                    .h(px(PILL_HEIGHT))
                                    .rounded(px(PILL_HEIGHT / 2.0))
                                    // Keep the text and the clear button off the curves.
                                    .pl(px(30.0))
                                    .suffix(div().w(px(6.0))),
                            ),
                        )
                        .child(pill(
                            row_button(
                                "discover-search".into(),
                                MusicIcon::Search,
                                "Search",
                                108.0,
                                compact,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                    this.load_discover(
                                        this.discover_search.read(cx).value().to_string(),
                                        cx,
                                    );
                                })),
                            PillTone::Outline,
                            false,
                            cx,
                        ))
                        .child(pill(
                            row_button(
                                "discover-trending".into(),
                                MusicIcon::TrendingUp,
                                "Trending",
                                124.0,
                                compact,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                    this.discover_search
                                        .update(cx, |input, cx| input.set_value("", window, cx));
                                    this.load_discover(String::new(), cx);
                                })),
                            if query.trim().is_empty() {
                                PillTone::Selected
                            } else {
                                PillTone::Outline
                            },
                            false,
                            cx,
                        )),
                )
                .child(
                    div()
                        .px_4()
                        .text_sm()
                        .text_color(red())
                        .child(if query.trim().is_empty() {
                            "Trending tracks"
                        } else {
                            "Search results"
                        }),
                )
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .text_xs()
                        .text_color(dynamic_subtitle(is_light))
                        .child("Play prepares a cached download before local playback; it is not streaming. Download saves tagged audio to your Music folder."),
                )
                .children(model.discover_audio_status.clone().map(|status| {
                    h_flex()
                        .px_4()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(dynamic_text(is_light))
                                .child(status),
                        )
                        .when(show_audio_cancel, |row| {
                            row.child(pill(
                                Button::new("discover-cancel-audio")
                                    .icon(MusicIcon::X)
                                    .label("Cancel")
                                    .px_4()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_discover_audio(cx)
                                    })),
                                PillTone::Outline,
                                false,
                                cx,
                            ))
                        })
                }))
                .children(model.discover_audio_error.clone().map(|error| {
                    div()
                        .px_4()
                        .py_2()
                        .w_full()
                        .whitespace_normal()
                        .text_sm()
                        .text_color(red())
                        .child(error)
                }))
                .child(crate::views::ui::smooth_scroll(
                    "discover-results",
                    div().p_3().child(content),
                )),
        )
}
