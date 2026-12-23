use std::rc::Rc;

use gpui_kit::assets::IconName as MusicIcon;
use gpui_kit::base::{v_virtual_list, VirtualList, VirtualListScrollHandle};
use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
/// Geometry `Size`, disambiguated from the component library's `Size` enum.
use gpui_kit::Size as GpuiSize;
use gpui_kit::*;

use crate::app::{folder_hints, Collection, LibraryTab, NoirPlayerModel, SortMode};
use crate::media::Track;
use crate::views::ui::motion::{keyed_scroll_handle, scroll_edges, smooth_wheel};
use crate::views::ui::{
    dynamic_bg, dynamic_divider, dynamic_hover, dynamic_muted, dynamic_row_hover, dynamic_subtitle,
    dynamic_text, format_duration, hinted_label, icon_text, img_from_image, menu_divider,
    menu_panel, menu_transition, pane_width, pill, red, red_a, search_field, smooth_scroll,
    tab_transition, top_fade, waveform, white, MenuItem, PillTone, PILL_HEIGHT,
};

const CONTENT_PADDING: f32 = 24.0;
const SORT_PICKER_WIDTH: f32 = 184.0;
const MEDIA_PICKER_WIDTH: f32 = 170.0;
/// Room for a folder name and its hint.
const HINTED_PICKER_WIDTH: f32 = 200.0;
const SORT_MENU_WIDTH: f32 = 230.0;
const MEDIA_MENU_WIDTH: f32 = 260.0;
const TOOLBAR_GAP: f32 = 8.0;
/// Below this pane width the pickers shrink to icons.
const ICON_PICKERS_BELOW: f32 = 840.0;
/// Below this pane width the toolbar moves under the title.
const STACKED_HEADER_BELOW: f32 = 600.0;
const HEADER_HEIGHT: f32 = 78.0;
const STACKED_HEADER_HEIGHT: f32 = 108.0;
const ROW_HEIGHT: f32 = 46.0;
const HEADING_HEIGHT: f32 = 40.0;
/// Home tab preview bound. The full queue is still handed to playback; only
/// the rows built per frame are capped.
const HOME_PREVIEW_ROWS: usize = 200;
/// Cards on the home "Recently Played" shelf; the row scrolls sideways.
const RECENT_SHELF_ITEMS: usize = 20;

pub fn render_library(
    model: &mut NoirPlayerModel,
    window: &mut Window,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let is_light = matches!(cx.theme().mode, gpui_kit::component::ThemeMode::Light);
    let tab = model.library_tab;
    let detail = model.library_detail.clone();
    let menus_open = model.sort_menu_open || model.media_menu_open;
    let layout = HeaderLayout::for_width(pane_width(model, window));
    let (filter_label, filter_hint) = media_filter_label(model);

    let body = match detail.as_ref() {
        Some(collection) => {
            let indices = model
                .sorted_indices(model.filtered_indices(model.collection_indices(collection), cx));
            collection_detail(model, collection.clone(), indices, window, is_light, cx)
        }
        None => match tab {
            LibraryTab::Music
            | LibraryTab::AllSongs
            | LibraryTab::Favourites
            | LibraryTab::RecentlyPlayed => songs_page(model, tab, window, is_light, cx),
            LibraryTab::Albums | LibraryTab::Artists => collection_grid(model, tab, is_light, cx),
            LibraryTab::Folders => folder_grid(model, is_light, cx),
        },
    };

    v_flex()
        .size_full()
        .min_h_0()
        .relative()
        .child(top_fade(is_light))
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .child(header(
                    model,
                    (filter_label, filter_hint),
                    layout,
                    window,
                    is_light,
                    cx,
                ))
                .child(tab_transition(
                    format!("library-body-{tab:?}-{detail:?}"),
                    body,
                )),
        )
        .when(menus_open, |d| {
            // This sits above the header, so a second click on a picker lands
            // here. Swallowing the click closes the menu instead of letting
            // the picker's own handler reopen what this just closed.
            d.child(
                div()
                    .id("library-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_menus(cx);
                    })),
            )
        })
        .when(model.media_menu_open, |d| {
            d.child(menu_transition(
                "media-menu-anim",
                media_menu(model, layout, is_light, cx),
            ))
        })
        .when(model.sort_menu_open, |d| {
            d.child(menu_transition(
                "sort-menu-anim",
                sort_menu(model, layout, is_light, cx),
            ))
        })
}

/// How the header fits its pane.
#[derive(Clone, Copy)]
struct HeaderLayout {
    icon_pickers: bool,
    stacked: bool,
}

impl HeaderLayout {
    fn for_width(width: f32) -> Self {
        Self {
            icon_pickers: width < ICON_PICKERS_BELOW,
            stacked: width < STACKED_HEADER_BELOW,
        }
    }

    /// Where a picker's menu starts: just under the toolbar.
    fn menu_top(self) -> f32 {
        if self.stacked {
            (STACKED_HEADER_HEIGHT + PILL_HEIGHT) / 2.0 + 24.0
        } else {
            (HEADER_HEIGHT + PILL_HEIGHT) / 2.0 + 6.0
        }
    }

    /// Distance from the pane's right edge to the sort picker's right edge.
    fn sort_menu_right(self) -> f32 {
        CONTENT_PADDING + PILL_HEIGHT + TOOLBAR_GAP
    }

    fn media_menu_right(self) -> f32 {
        let sort_width = if self.icon_pickers {
            PILL_HEIGHT
        } else {
            SORT_PICKER_WIDTH
        };
        self.sort_menu_right() + sort_width + TOOLBAR_GAP
    }
}

/// Page title, library search, and the media/sort pickers.
fn header(
    model: &NoirPlayerModel,
    (filter_label, filter_hint): (String, Option<String>),
    layout: HeaderLayout,
    window: &Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let title = match model.library_detail.as_ref() {
        Some(collection) => collection.name().to_string(),
        None => match model.library_tab {
            LibraryTab::Music => "Your Library".to_string(),
            LibraryTab::AllSongs => "All Songs".to_string(),
            LibraryTab::Favourites => "Favorites".to_string(),
            LibraryTab::Albums => "Albums".to_string(),
            LibraryTab::Artists => "Artists".to_string(),
            LibraryTab::Folders => "Folders".to_string(),
            LibraryTab::RecentlyPlayed => "Recently Played".to_string(),
        },
    };
    let in_detail = model.library_detail.is_some() || model.library_tab == LibraryTab::AllSongs;
    let filtered = model.selected_folder_filter.is_some();

    let heading = h_flex()
        .min_w_0()
        .items_center()
        .gap(px(10.0))
        .when(in_detail, |d| {
            d.child(
                div()
                    .id("library-back")
                    .size(px(32.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(dynamic_subtitle(is_light))
                    .hover(move |s| {
                        s.bg(dynamic_row_hover(is_light))
                            .text_color(dynamic_text(is_light))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.library_detail.is_some() {
                            this.library_detail = None;
                        } else {
                            this.library_tab = LibraryTab::Music;
                        }
                        cx.notify();
                    }))
                    .child(icon_text(MusicIcon::ChevronLeft, 20.0)),
            )
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(dynamic_text(is_light))
                .child(title),
        );

    let toolbar = h_flex()
        .min_w_0()
        .items_center()
        .justify_end()
        .gap(px(TOOLBAR_GAP))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .max_w(px(470.0))
                .child(search_field(&model.library_search, window, cx)),
        )
        .child(picker_button(
            Picker {
                id: "library-media-picker",
                role: "Filter",
                icon: MusicIcon::ListFilter,
                label: filter_label,
                hint: filter_hint.clone(),
                width: if filter_hint.is_some() {
                    HINTED_PICKER_WIDTH
                } else {
                    MEDIA_PICKER_WIDTH
                },
                active: filtered,
                open: model.media_menu_open,
            },
            layout.icon_pickers,
            cx.listener(|this, _, _, cx| {
                this.media_menu_open = !this.media_menu_open;
                this.sort_menu_open = false;
                cx.notify();
            }),
            is_light,
            cx,
        ))
        .child(picker_button(
            Picker {
                id: "library-sort-picker",
                role: "Sort",
                icon: MusicIcon::ArrowUpDown,
                label: model.sort_mode.label().to_string(),
                hint: None,
                width: SORT_PICKER_WIDTH,
                active: false,
                open: model.sort_menu_open,
            },
            layout.icon_pickers,
            cx.listener(|this, _, _, cx| {
                this.sort_menu_open = !this.sort_menu_open;
                this.media_menu_open = false;
                cx.notify();
            }),
            is_light,
            cx,
        ))
        .child(rescan_button(model.scanning, cx));

    if layout.stacked {
        v_flex()
            .w_full()
            .flex_shrink_0()
            .h(px(STACKED_HEADER_HEIGHT))
            .px(px(CONTENT_PADDING))
            .gap(px(TOOLBAR_GAP))
            .justify_center()
            .child(heading)
            .child(toolbar.w_full())
    } else {
        h_flex()
            .w_full()
            .flex_shrink_0()
            .h(px(HEADER_HEIGHT))
            .px(px(CONTENT_PADDING))
            .gap(px(16.0))
            .items_center()
            .child(heading.flex_shrink_0().max_w(px(280.0)))
            .child(toolbar.flex_1())
    }
}

/// The chosen filter's name, and its hint when another folder shares it.
fn media_filter_label(model: &mut NoirPlayerModel) -> (String, Option<String>) {
    let Some(selected) = model.selected_folder_filter.clone() else {
        return ("All Media".to_string(), None);
    };
    let folders: Vec<_> = model
        .folder_counts()
        .iter()
        .map(|(folder, _)| folder.clone())
        .collect();
    let hint = folders
        .iter()
        .zip(folder_hints(&folders))
        .find(|(folder, _)| **folder == selected)
        .and_then(|(_, hint)| hint);
    (folder_name(&selected), hint)
}

fn folder_name(folder: &std::path::Path) -> String {
    folder
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Folder")
        .to_string()
}

/// One of the header's dropdown triggers.
struct Picker {
    id: &'static str,
    /// What the picker does, for its tooltip and screen readers.
    role: &'static str,
    icon: MusicIcon,
    label: String,
    /// Tells a repeated folder name apart.
    hint: Option<String>,
    width: f32,
    /// Whether the choice differs from the default.
    active: bool,
    open: bool,
}

fn picker_button(
    picker: Picker,
    icon_only: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    is_light: bool,
    cx: &App,
) -> Button {
    let mut description = format!("{}: {}", picker.role, picker.label);
    if let Some(hint) = &picker.hint {
        description = format!("{description} ({hint})");
    }
    let description = SharedString::from(description);
    let button = Button::new(picker.id)
        // The pickers were never tab stops.
        .tab_stop(false)
        .accessibility_label(description.clone())
        .on_click(handler);
    let button = if icon_only {
        button
            .icon(picker.icon)
            .tooltip(description)
            .w(px(PILL_HEIGHT))
    } else {
        button.w(px(picker.width)).px(px(12.0)).child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.0))
                // The button's line height of 1 clips descenders.
                .line_height(relative(1.5))
                .child(
                    div()
                        .flex_shrink_0()
                        .when(picker.active, |d| d.text_color(red()))
                        .child(icon_text(picker.icon, 18.0)),
                )
                .child(div().flex_1().min_w_0().child(hinted_label(
                    picker.label.into(),
                    picker.hint.map(SharedString::from),
                    dynamic_muted(is_light),
                )))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(dynamic_muted(is_light))
                        .child(icon_text(MusicIcon::ChevronDown, 16.0)),
                ),
        )
    };
    let tone = if picker.active {
        PillTone::Selected
    } else {
        PillTone::Outline
    };
    pill(button, tone, false, cx).when(picker.open, |b| b.border_color(red_a(0.70)))
}

fn rescan_button(scanning: bool, cx: &mut Context<NoirPlayerModel>) -> Button {
    let label = if scanning {
        "Scanning music folders..."
    } else {
        "Rescan library"
    };
    let button = Button::new("library-rescan")
        .icon(MusicIcon::RefreshCw)
        .tab_stop(false)
        .tooltip(label)
        .accessibility_label(label)
        .w(px(PILL_HEIGHT))
        .on_click(cx.listener(|this, _, _, cx| this.rescan(cx)));
    pill(button, PillTone::Outline, false, cx).when(scanning, |b| b.text_color(red()))
}

/// Places a picker's menu under the toolbar. It stops short of the bottom of
/// the pane and scrolls when its entries do not fit.
fn picker_menu(
    id: &'static str,
    layout: HeaderLayout,
    right: f32,
    width: f32,
    is_light: bool,
    entries: Vec<AnyElement>,
) -> Div {
    v_flex()
        .absolute()
        .top(px(layout.menu_top()))
        .bottom(px(8.0))
        .right(px(right))
        .w(px(width))
        .child(
            menu_panel(is_light)
                .id(id)
                .min_h_0()
                .overflow_y_scroll()
                // Keeps the wheel and clicks between rows off the page behind.
                .occlude()
                .children(entries),
        )
}

fn sort_icon(mode: SortMode) -> MusicIcon {
    match mode {
        SortMode::TitleAsc => MusicIcon::ArrowDownAZ,
        SortMode::TitleDesc => MusicIcon::ArrowDownZA,
        SortMode::Artist => MusicIcon::User,
        SortMode::Album => MusicIcon::Disc3,
        SortMode::RecentlyAdded => MusicIcon::Calendar,
        SortMode::Duration => MusicIcon::Clock,
        SortMode::RecentlyPlayed => MusicIcon::RotateCcwClock,
    }
}

fn sort_menu(
    model: &NoirPlayerModel,
    layout: HeaderLayout,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let active = model.sort_mode;
    let entries = SortMode::ALL
        .map(|mode| {
            MenuItem::new(
                SharedString::from(format!("sort-{mode:?}")),
                sort_icon(mode),
                mode.label(),
            )
            .selected(mode == active)
            .on_click(cx.listener(move |this, _, _, cx| this.set_sort_mode(mode, cx)))
            .into_any_element()
        })
        .into();
    picker_menu(
        "sort-menu",
        layout,
        layout.sort_menu_right(),
        SORT_MENU_WIDTH,
        is_light,
        entries,
    )
}

fn media_menu(
    model: &mut NoirPlayerModel,
    layout: HeaderLayout,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let selected = model.selected_folder_filter.clone();
    let mut entries = vec![
        MenuItem::new("media-all", MusicIcon::Music, "All Media")
            .selected(selected.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.set_folder_filter(None, cx)))
            .into_any_element(),
        menu_divider(is_light).into_any_element(),
    ];
    let counts = model.folder_counts();
    let folders: Vec<_> = counts.iter().map(|(folder, _)| folder.clone()).collect();
    let rows = counts.iter().zip(folder_hints(&folders));
    entries.extend(rows.map(|((folder, count), hint)| {
        let target = folder.clone();
        MenuItem::new(
            SharedString::from(format!("media-folder-{}", folder.display())),
            MusicIcon::Folder,
            folder_name(folder),
        )
        .hint(hint)
        .trailing(format!("({count})"))
        .selected(selected.as_ref() == Some(folder))
        .on_click(
            cx.listener(move |this, _, _, cx| this.set_folder_filter(Some(target.clone()), cx)),
        )
        .into_any_element()
    }));
    picker_menu(
        "media-menu",
        layout,
        layout.media_menu_right(),
        MEDIA_MENU_WIDTH,
        is_light,
        entries,
    )
}

/// Library, Favorites and Recently played all render the same page: an
/// optional hero, the recently played shelf, and the sorted song list.
fn songs_page(
    model: &NoirPlayerModel,
    tab: LibraryTab,
    window: &mut Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let indices = model.sorted_indices(model.filtered_indices(model.tab_indices(), cx));
    let queue: Rc<[usize]> = Rc::from(indices.as_slice());
    let recent = model.recently_played_indices();
    let searching = !model.library_search.read(cx).value().is_empty();
    let show_hero = tab == LibraryTab::Music && !searching;
    let show_recent = tab == LibraryTab::Music && !searching && !recent.is_empty();
    let list_title = match tab {
        LibraryTab::Favourites => "Favorite Songs",
        LibraryTab::RecentlyPlayed => "Recently Played",
        LibraryTab::AllSongs => "All Songs",
        _ => "Your Songs",
    };
    // The home page previews the list, so it offers "See all"; the history
    // page offers to forget what it is showing instead.
    let trailing = if tab == LibraryTab::Music && !searching {
        Some(
            see_all_link(
                "songs-see-all",
                cx.listener(|this, _, _, cx| {
                    this.library_tab = LibraryTab::AllSongs;
                    this.library_detail = None;
                    cx.notify();
                }),
            )
            .into_any_element(),
        )
    } else if tab == LibraryTab::RecentlyPlayed && !indices.is_empty() {
        Some(
            clear_history_link(
                "recent-clear",
                is_light,
                cx.listener(|this, _, _, cx| this.clear_recently_played(cx)),
            )
            .into_any_element(),
        )
    } else {
        None
    };
    let empty = match tab {
        LibraryTab::Favourites => (
            "No favorites yet",
            "Tap the heart beside a song to keep it here.",
        ),
        LibraryTab::RecentlyPlayed => (
            "Nothing played yet",
            "Songs you play show up here, newest first.",
        ),
        _ => (
            "No matching songs",
            "Search another title, artist or album, or add a folder in Settings.",
        ),
    };

    // The home page carries the hero and the shelf, so it scrolls as one
    // document with a bounded preview. Every other list is virtualized: only
    // the visible rows are built, no matter how large the library is.
    if show_hero || show_recent {
        let preview: Vec<usize> = indices.iter().copied().take(HOME_PREVIEW_ROWS).collect();
        return smooth_scroll(
            format!("library-scroll-{tab:?}"),
            v_flex()
                .w_full()
                .px(px(CONTENT_PADDING))
                .pb(px(20.0))
                .gap(px(24.0))
                .when(show_hero, |d| d.child(hero(model, is_light)))
                .when(show_recent, |d| {
                    d.child(recently_played_shelf(model, recent, window, is_light, cx))
                })
                .child(if indices.is_empty() {
                    empty_state(empty.0, empty.1, is_light).into_any_element()
                } else {
                    song_table_inner(
                        model, list_title, trailing, &preview, queue, None, is_light, cx,
                    )
                }),
        )
        .into_any_element();
    }
    if indices.is_empty() {
        return smooth_scroll(
            format!("library-scroll-{tab:?}"),
            v_flex()
                .w_full()
                .px(px(CONTENT_PADDING))
                .pb(px(20.0))
                .child(empty_state(empty.0, empty.1, is_light)),
        )
        .into_any_element();
    }

    virtual_song_section(
        model,
        format!("library-virtual-{tab:?}"),
        list_title,
        trailing,
        &indices,
        queue,
        None,
        None,
        window,
        is_light,
        cx,
    )
}

fn collection_detail(
    model: &NoirPlayerModel,
    collection: Collection,
    indices: Vec<usize>,
    window: &mut Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let name = collection.name().to_string();
    if indices.is_empty() {
        return smooth_scroll(
            format!("library-detail-{name}"),
            v_flex()
                .w_full()
                .px(px(CONTENT_PADDING))
                .pb(px(20.0))
                .child(empty_state(
                    "Nothing to play here",
                    "Album and artist details come from file tags.",
                    is_light,
                )),
        )
        .into_any_element();
    }
    let queue: Rc<[usize]> = Rc::from(indices.as_slice());
    virtual_song_section(
        model,
        format!("library-detail-{name}"),
        "Songs",
        None,
        &indices,
        queue,
        None,
        None,
        window,
        is_light,
        cx,
    )
}

/// Greeting banner with the library totals.
fn hero(model: &NoirPlayerModel, is_light: bool) -> Div {
    let songs = model.library_len();
    let albums = model.albums.len();
    let artists = model.artists.len();
    let playing = model.is_playing;
    let meter = model.audio_meter();

    div()
        .w_full()
        .h(px(126.0))
        .rounded_lg()
        .relative()
        .overflow_hidden()
        .bg(if is_light {
            red_a(0.08)
        } else {
            rgb(0x160709).into()
        })
        .border_1()
        .border_color(if is_light {
            red_a(0.18)
        } else {
            red_a(0.22)
        })
        .child(
            // Corner radius has to be repeated: the clip mask is rectangular,
            // so a square overlay would paint over the rounded corners.
            div()
                .absolute()
                .inset_0()
                .rounded_lg()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(red_a(if is_light { 0.16 } else { 0.30 }), 0.0),
                    linear_color_stop(red_a(0.0), 1.0),
                )),
        )
        .child(
            div()
                .absolute()
                .right(px(28.0))
                .top(px(30.0))
                .child(waveform("hero-wave", 44, 2.5, 3.0, 62.0, playing, meter)),
        )
        .child(
            v_flex()
                .relative()
                .size_full()
                .justify_center()
                .px(px(26.0))
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(red())
                        .child(greeting()),
                )
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(dynamic_text(is_light))
                        .child("Your music, your story."),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(dynamic_subtitle(is_light))
                        .child(if model.scanning {
                            "Scanning music folders...".to_string()
                        } else {
                            format!(
                                "{songs} songs  \u{2022}  {albums} albums  \u{2022}  {artists} artists"
                            )
                        }),
                ),
        )
}

fn greeting() -> &'static str {
    use chrono::Timelike;
    match chrono::Local::now().hour() {
        5..=11 => "GOOD MORNING",
        12..=16 => "GOOD AFTERNOON",
        17..=21 => "GOOD EVENING",
        _ => "GOOD NIGHT",
    }
}

fn recently_played_shelf(
    model: &NoirPlayerModel,
    recent: Vec<usize>,
    window: &mut Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> Div {
    let shown: Vec<usize> = recent.iter().copied().take(RECENT_SHELF_ITEMS).collect();
    let queue = shown.clone();
    // The shelf scrolls sideways. Its handle is kept across the per-tick
    // re-renders, or the row would snap back to the start while a song plays.
    let scroll = keyed_scroll_handle("recent-shelf", window, cx);
    let (fade_before, fade_after) = scroll_edges(
        f32::from(scroll.offset().x),
        f32::from(scroll.max_offset().x),
    );
    let page_bg = dynamic_bg(is_light);

    v_flex()
        .w_full()
        .gap(px(12.0))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(dynamic_text(is_light))
                        .child("Recently Played"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(clear_history_link(
                            "shelf-clear",
                            is_light,
                            cx.listener(|this, _, _, cx| this.clear_recently_played(cx)),
                        ))
                        .child(see_all_link(
                            "recent-see-all",
                            cx.listener(|this, _, _, cx| {
                                this.library_tab = LibraryTab::RecentlyPlayed;
                                this.library_detail = None;
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(
            div()
                .relative()
                .w_full()
                .child(
                    h_flex()
                        .id("recent-shelf")
                        .w_full()
                        .gap(px(16.0))
                        .overflow_x_scroll()
                        .lock_scroll_axis()
                        .track_scroll(&scroll)
                        .children(shown.iter().map(|&index| {
                            let queue = queue.clone();
                            let Some(track) = model.tracks.get(index) else {
                                return div().id(("recent-missing", index));
                            };
                            let playing = model.current == Some(index);
                            v_flex()
                                .id(("recent-card", index))
                                .w(px(158.0))
                                .flex_shrink_0()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.88))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_collection(queue.clone(), index, cx);
                                }))
                                .child(
                                    div()
                                        .size(px(158.0))
                                        .rounded_xl()
                                        .overflow_hidden()
                                        .relative()
                                        .child(artwork_thumb(track, 158.0))
                                        .when(playing, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .inset_0()
                                                    .border_2()
                                                    .border_color(red())
                                                    .rounded_xl(),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if playing {
                                            red()
                                        } else {
                                            dynamic_text(is_light)
                                        })
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(track.title.clone()),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_xs()
                                        .text_color(dynamic_subtitle(is_light))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(track.artist.clone()),
                                )
                        })),
                )
                .when(fade_before, |d| d.child(shelf_fade(page_bg, true)))
                .when(fade_after, |d| d.child(shelf_fade(page_bg, false)))
                .child(smooth_wheel(
                    "recent-shelf",
                    &scroll,
                    Axis::Horizontal,
                    true,
                )),
        )
}

/// A soft fade over one end of the shelf, hinting that more cards wait past it.
fn shelf_fade(page_bg: Hsla, leading: bool) -> Div {
    let (start, end) = if leading { (1.0, 0.0) } else { (0.0, 1.0) };
    let edge = div().absolute().top_0().bottom_0().w(px(56.0));
    let edge = if leading {
        edge.left_0()
    } else {
        edge.right_0()
    };
    edge.bg(linear_gradient(
        90.0,
        linear_color_stop(page_bg.opacity(start), 0.0),
        linear_color_stop(page_bg.opacity(end), 1.0),
    ))
}

/// The song list: a column header, then one block per alphabetical section.
/// Forgets the play history, beside the heading of whatever is showing it.
pub fn clear_history_link(
    id: &'static str,
    is_light: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_sm()
        .text_color(dynamic_subtitle(is_light))
        .hover(|s| s.text_color(red()))
        .on_click(handler)
        .child(icon_text(MusicIcon::Trash, 15.0))
        .child("Clear history")
}

/// A "See all" link, matching the one above the recently played shelf.
pub fn see_all_link(
    id: &'static str,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_sm()
        .text_color(red())
        .hover(|s| s.opacity(0.8))
        .on_click(handler)
        .child("See all")
        .child(icon_text(MusicIcon::ArrowRight, 16.0))
}

/// One flattened row of a virtualized song list.
#[derive(Clone, Copy)]
enum SongListRow {
    Heading(char, usize),
    Song { index: usize, position: usize },
    Trailing(usize),
}

/// Builds one trailing row by its position among the trailing rows.
pub type TrailingRowRender = Rc<dyn Fn(usize, &mut Context<NoirPlayerModel>) -> AnyElement>;

/// Fixed-height rows appended after the songs of a virtual song list (the
/// playlist page's unavailable files), built only while visible.
pub struct TrailingRows {
    pub height: f32,
    pub count: usize,
    pub render: TrailingRowRender,
}

fn flatten_rows(
    model: &NoirPlayerModel,
    indices: &[usize],
    trailing: Option<&TrailingRows>,
) -> (Vec<SongListRow>, Rc<Vec<GpuiSize<Pixels>>>) {
    let sections = model.letter_sections_slice(indices);
    let extra = sections.len() + trailing.map_or(0, |rows| rows.count);
    let mut rows = Vec::with_capacity(indices.len() + extra);
    let mut sizes = Vec::with_capacity(indices.len() + extra);
    let mut position = 0usize;
    for (letter, songs) in &sections {
        if let Some(letter) = letter {
            rows.push(SongListRow::Heading(*letter, songs.len()));
            sizes.push(size(px(800.0), px(HEADING_HEIGHT)));
        }
        for &index in songs {
            position += 1;
            rows.push(SongListRow::Song { index, position });
            sizes.push(size(px(800.0), px(ROW_HEIGHT)));
        }
    }
    if let Some(trailing) = trailing {
        for row in 0..trailing.count {
            rows.push(SongListRow::Trailing(row));
            sizes.push(size(px(800.0), px(trailing.height)));
        }
    }
    (rows, Rc::new(sizes))
}

/// The scroll handle for a virtual list, kept across renders.
///
/// It must survive re-renders, or the list snaps back to the top on every
/// one — which happens every tick while a song plays. `use_keyed_state` is
/// the same mechanism `SmoothScroll` uses for exactly this reason: a fresh
/// `VirtualListScrollHandle` each render would carry a fresh, zeroed offset.
pub fn keyed_virtual_scroll(
    list_id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> VirtualListScrollHandle {
    window
        .use_keyed_state((list_id.clone(), "vlist-scroll"), cx, |_, _| {
            VirtualListScrollHandle::new()
        })
        .read(cx)
        .clone()
}

/// Wraps a virtual list with a visible, draggable scrollbar overlay, matching
/// every other scrollable view in the app (`smooth_scroll` pairs one the same
/// way), and eases its mouse-wheel scrolling like `smooth_scroll` does.
pub fn with_virtual_scrollbar(
    list: VirtualList,
    handle: &VirtualListScrollHandle,
    list_id: ElementId,
) -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(list)
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(handle)
                    .id((list_id.clone(), "scrollbar"))
                    .viewport_from_layout(),
            ),
        )
        .child(smooth_wheel(
            (list_id, "wheel"),
            handle.base_handle(),
            Axis::Vertical,
            false,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn virtual_song_list(
    model: &NoirPlayerModel,
    list_id: impl Into<ElementId>,
    indices: &[usize],
    queue: Rc<[usize]>,
    playlist: Option<SharedString>,
    trailing: Option<TrailingRows>,
    window: &mut Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let list_id: ElementId = list_id.into();
    let handle = keyed_virtual_scroll(&list_id, window, cx);

    let (rows, item_sizes) = flatten_rows(model, indices, trailing.as_ref());
    let rows = Rc::new(rows);
    let trailing = trailing.map(|rows| rows.render);
    let view = cx.entity();
    let list = v_virtual_list(
        view,
        list_id.clone(),
        item_sizes,
        move |this, range, _, cx| {
            range
                .map(|position| match rows[position] {
                    SongListRow::Heading(letter, count) => {
                        letter_heading(letter, count, is_light).into_any_element()
                    }
                    SongListRow::Song { index, position } => song_row(
                        this,
                        index,
                        position,
                        queue.clone(),
                        playlist.clone(),
                        is_light,
                        cx,
                    ),
                    SongListRow::Trailing(row) => match &trailing {
                        Some(render) => render(row, cx),
                        None => div().into_any_element(),
                    },
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(&handle);

    with_virtual_scrollbar(list, &handle, list_id)
}

/// A fixed title + column header with a virtualized list filling the rest of
/// the view. Only the visible rows are built per frame.
#[allow(clippy::too_many_arguments)]
pub fn virtual_song_section(
    model: &NoirPlayerModel,
    list_id: impl Into<ElementId>,
    title: &str,
    trailing: Option<AnyElement>,
    indices: &[usize],
    queue: Rc<[usize]>,
    playlist: Option<SharedString>,
    trailing_rows: Option<TrailingRows>,
    window: &mut Window,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    v_flex()
        .w_full()
        .flex_1()
        .min_h_0()
        .px(px(CONTENT_PADDING))
        .pb(px(20.0))
        .gap(px(10.0))
        .child(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(dynamic_text(is_light))
                        .child(title.to_string()),
                )
                .children(trailing),
        )
        .child(column_header(is_light))
        .child(div().w_full().flex_1().min_h_0().child(virtual_song_list(
            model,
            list_id,
            indices,
            queue,
            playlist,
            trailing_rows,
            window,
            is_light,
            cx,
        )))
        .into_any_element()
}

/// Fully rendered (non-virtualized) song list for the home preview, which is
/// bounded to `HOME_PREVIEW_ROWS` and scrolls with the hero and shelf.
#[allow(clippy::too_many_arguments)]
fn song_table_inner(
    model: &NoirPlayerModel,
    title: &str,
    see_all: Option<AnyElement>,
    render: &[usize],
    queue: Rc<[usize]>,
    playlist: Option<SharedString>,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let sections = model.letter_sections_slice(render);
    let mut position = 0usize;
    let mut list = v_flex().w_full().gap(px(2.0));
    for (letter, songs) in &sections {
        if let Some(letter) = letter {
            list = list.child(letter_heading(*letter, songs.len(), is_light));
        }
        for &index in songs {
            position += 1;
            list = list.child(song_row(
                model,
                index,
                position,
                queue.clone(),
                playlist.clone(),
                is_light,
                cx,
            ));
        }
    }

    v_flex()
        .w_full()
        .gap(px(10.0))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(dynamic_text(is_light))
                        .child(title.to_string()),
                )
                .children(see_all),
        )
        .child(column_header(is_light))
        .child(list)
        .into_any_element()
}

fn column_header(is_light: bool) -> Div {
    h_flex()
        .w_full()
        .h(px(30.0))
        .px(px(10.0))
        .items_center()
        .gap(px(12.0))
        .text_xs()
        .text_color(dynamic_muted(is_light))
        .border_b_1()
        .border_color(dynamic_divider(is_light))
        .child(div().w(px(26.0)).child("#"))
        .child(div().w(px(36.0)))
        .child(div().flex_1().min_w_0().truncate().child("Title"))
        .child(div().w(px(330.0)).child("Artist / Album"))
        .child(div().w(px(70.0)).child("Duration"))
        .child(div().w(px(96.0)))
}

fn letter_heading(letter: char, count: usize, is_light: bool) -> Div {
    h_flex()
        .w_full()
        .items_center()
        .gap(px(10.0))
        .pt(px(14.0))
        .pb(px(4.0))
        .px(px(10.0))
        .child(
            div()
                .size(px(22.0))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .bg(red_a(0.16))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(red())
                .child(letter.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(dynamic_muted(is_light))
                .child(format!("{count}")),
        )
        .child(div().flex_1().h(px(1.0)).bg(dynamic_divider(is_light)))
}

#[allow(clippy::too_many_arguments)]
pub fn song_row(
    model: &NoirPlayerModel,
    index: usize,
    position: usize,
    queue: Rc<[usize]>,
    playlist: Option<SharedString>,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let Some(track) = model.tracks.get(index) else {
        return div().into_any_element();
    };
    let is_current = model.current == Some(index);
    let favourite = model.is_favourite(index);
    let group = SharedString::from(format!("song-group-{index}"));
    let play_queue = queue.clone();

    h_flex()
        .id(("song", index))
        .group(group.clone())
        .w_full()
        .h(px(46.0))
        .px(px(10.0))
        .items_center()
        .gap(px(12.0))
        .rounded_lg()
        .cursor_pointer()
        .when(is_current, |d| d.bg(red_a(0.10)))
        .when(!is_current, |d| {
            d.hover(move |s| s.bg(dynamic_row_hover(is_light)))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.play_collection(play_queue.to_vec(), index, cx);
        }))
        .child(
            div()
                .w(px(26.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(if is_current {
                    red()
                } else {
                    dynamic_muted(is_light)
                })
                .child(if is_current {
                    waveform(
                        &format!("row-wave-{index}"),
                        3,
                        2.5,
                        2.0,
                        14.0,
                        model.is_playing,
                        model.audio_meter(),
                    )
                    .into_any_element()
                } else {
                    div().child(format!("{position}")).into_any_element()
                }),
        )
        .child(artwork_thumb(track, 36.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if is_current {
                    red()
                } else {
                    dynamic_text(is_light)
                })
                .overflow_hidden()
                .text_ellipsis()
                .child(track.title.clone()),
        )
        .child(
            h_flex()
                .w(px(330.0))
                .flex_shrink_0()
                .gap(px(6.0))
                .text_xs()
                .text_color(dynamic_subtitle(is_light))
                .child(
                    div()
                        .max_w(px(150.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(track.artist.clone()),
                )
                .child(div().text_color(dynamic_muted(is_light)).child("\u{2022}"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(dynamic_muted(is_light))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(album_line(track)),
                ),
        )
        .child(
            div()
                .w(px(70.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(dynamic_muted(is_light))
                .child(format_duration(track.duration)),
        )
        .child(
            h_flex()
                .w(px(96.0))
                .flex_shrink_0()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .child(
                    h_flex()
                        .id(("song-play", index))
                        .h(px(26.0))
                        .px(px(10.0))
                        .items_center()
                        .gap(px(4.0))
                        .rounded_full()
                        .bg(red())
                        .text_color(white(1.0))
                        .cursor_pointer()
                        .opacity(0.0)
                        .group_hover(group.clone(), |s| s.opacity(1.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_collection(queue.to_vec(), index, cx);
                        }))
                        .child(icon_text(MusicIcon::Play, 12.0))
                        .child(div().text_xs().child("Play")),
                )
                .child(
                    div()
                        .id(("song-favourite", index))
                        .size(px(26.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(if favourite {
                            red()
                        } else {
                            dynamic_muted(is_light)
                        })
                        .when(!favourite, |d| {
                            d.opacity(0.0)
                                .group_hover(group.clone(), |s| s.opacity(1.0))
                        })
                        .hover(move |s| s.bg(dynamic_hover(is_light)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_favourite(index, cx);
                        }))
                        .child(icon_text(MusicIcon::Heart, 14.0)),
                )
                .child(
                    div()
                        .id(("song-more", index))
                        .size(px(26.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(dynamic_muted(is_light))
                        .hover(move |s| {
                            s.bg(dynamic_hover(is_light))
                                .text_color(dynamic_text(is_light))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.song_actions_dialog(
                                index,
                                playlist.clone().map(|name| name.to_string()),
                                window,
                                cx,
                            );
                        }))
                        .child(icon_text(MusicIcon::Ellipsis, 16.0)),
                ),
        )
        .into_any_element()
}

/// "Album - Year", unless the album tag already spells the year out.
pub fn album_line(track: &Track) -> String {
    match track.year {
        Some(year) if !track.album.contains(&year.to_string()) => {
            format!("{} - {year}", track.album)
        }
        _ => track.album.clone(),
    }
}

pub fn artwork_thumb(track: &Track, size: f32) -> AnyElement {
    // The scan-time cached image renders with no copy and no hash. Falling
    // back to raw bytes would re-pay both on every frame.
    if let Some(image) = track.artwork_image.clone() {
        return img_from_image(image)
            .size(px(size))
            .rounded_lg()
            .flex_shrink_0()
            .into_any_element();
    }
    div()
        .size(px(size))
        .rounded_lg()
        .flex_shrink_0()
        .bg(red_a(0.12))
        .flex()
        .items_center()
        .justify_center()
        .text_color(red())
        .child(icon_text(MusicIcon::Music4, size * 0.6))
        .into_any_element()
}

pub fn empty_state(msg: &str, sub: &str, is_light: bool) -> Div {
    v_flex()
        .w_full()
        .py(px(70.0))
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(
            div()
                .text_color(if is_light {
                    hsla(0.0, 0.0, 0.1, 0.22)
                } else {
                    white(0.2)
                })
                .child(icon_text(MusicIcon::Music4, 64.0)),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(dynamic_text(is_light))
                .child(msg.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(dynamic_subtitle(is_light))
                .child(sub.to_string()),
        )
}

/// Album and artist cards.
fn collection_grid(
    model: &NoirPlayerModel,
    tab: LibraryTab,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let groups = if tab == LibraryTab::Albums {
        &model.albums
    } else {
        &model.artists
    };
    let visible: Vec<_> = groups
        .iter()
        .filter_map(|(name, indices)| {
            let filtered = model.filtered_indices(indices.clone(), cx);
            (!filtered.is_empty()).then(|| (name.clone(), filtered))
        })
        .collect();

    if visible.is_empty() {
        return empty_state(
            "No matching collections",
            "Album and artist information comes from file tags.",
            is_light,
        )
        .into_any_element();
    }

    smooth_scroll(
        format!("collections-scroll-{tab:?}"),
        div().w_full().px(px(CONTENT_PADDING)).pb(px(20.0)).child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(px(18.0))
                .children(visible.into_iter().map(|(name, songs)| {
                    let collection = if tab == LibraryTab::Albums {
                        Collection::Album(name.clone())
                    } else {
                        Collection::Artist(name.clone())
                    };
                    let artwork = songs
                        .iter()
                        .find_map(|&index| model.tracks.get(index))
                        .cloned();
                    collection_card(
                        ElementId::from(SharedString::from(format!("collection-{tab:?}-{name}"))),
                        name.clone(),
                        format!("{} songs", songs.len()),
                        artwork.as_ref(),
                        if tab == LibraryTab::Albums {
                            MusicIcon::Disc3
                        } else {
                            MusicIcon::Mic
                        },
                        is_light,
                        cx.listener(move |this, _, _, cx| {
                            this.library_detail = Some(collection.clone());
                            cx.notify();
                        }),
                    )
                })),
        ),
    )
    .into_any_element()
}

fn folder_grid(
    model: &NoirPlayerModel,
    is_light: bool,
    cx: &mut Context<NoirPlayerModel>,
) -> AnyElement {
    let folders = model.effective_music_folders();
    if folders.is_empty() {
        return empty_state(
            "No folders configured",
            "Add music folders in Settings (Ctrl+,).",
            is_light,
        )
        .into_any_element();
    }

    smooth_scroll(
        "folders-scroll",
        div().w_full().px(px(CONTENT_PADDING)).pb(px(20.0)).child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(px(18.0))
                .children(folders.into_iter().map(|folder| {
                    let count = model
                        .tracks
                        .iter()
                        .filter(|track| track.path.starts_with(&folder))
                        .count();
                    let name = folder
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Folder")
                        .to_string();
                    let target = folder.clone();
                    collection_card(
                        ElementId::from(SharedString::from(format!(
                            "folder-card-{}",
                            folder.display()
                        ))),
                        name,
                        format!("{count} songs"),
                        None,
                        MusicIcon::Folder,
                        is_light,
                        cx.listener(move |this, _, _, cx| {
                            this.library_detail = Some(Collection::Folder(target.clone()));
                            cx.notify();
                        }),
                    )
                })),
        ),
    )
    .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn collection_card(
    id: ElementId,
    name: String,
    subtitle: String,
    artwork: Option<&Track>,
    fallback: MusicIcon,
    is_light: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .w(px(168.0))
        .gap(px(8.0))
        .p(px(10.0))
        .rounded_xl()
        .cursor_pointer()
        .hover(move |s| s.bg(dynamic_row_hover(is_light)))
        .on_click(handler)
        .child(
            match artwork.and_then(|track| track.artwork_image.clone()) {
                Some(image) => img_from_image(image)
                    .size(px(148.0))
                    .rounded_lg()
                    .into_any_element(),
                None => div()
                    .size(px(148.0))
                    .rounded_lg()
                    .bg(red_a(0.12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(red())
                    .child(icon_text(fallback, 64.0))
                    .into_any_element(),
            },
        )
        .child(
            div()
                .w_full()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(dynamic_text(is_light))
                .overflow_hidden()
                .text_ellipsis()
                .child(name),
        )
        .child(
            div()
                .w_full()
                .text_xs()
                .text_color(dynamic_subtitle(is_light))
                .overflow_hidden()
                .text_ellipsis()
                .child(subtitle),
        )
}
