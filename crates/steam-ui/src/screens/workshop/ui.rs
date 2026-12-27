//! View layer of the Workshop screen.
//!
//! Browse, Subscribed and Installed share one toolbar (tabs + search) and a
//! responsive three-column card grid. A Browse list with a collection gets a
//! wide "Featured collection" banner on top. The item page has a top bar, a
//! large preview with a gallery, an action panel on the right, related items
//! and comments.

use iced::widget::{
    button, column, container, image, mouse_area, progress_bar, responsive, row, scrollable, stack, text, text_input,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use super::{DownloadUi, Message, Mode, State, MAX_DESCRIPTION_CHARS, MAX_DETAIL_PREVIEWS};
use crate::data::model::{
    fmt_disk_bytes, AppId, InstallStatus, InstalledWorkshopItem, WorkshopItem, WorkshopSort,
};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Role, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

const HERO_HEIGHT: f32 = 196.0;
const SIDE_WIDTH: f32 = 360.0;
const GAP: f32 = 24.0;

// -- entry --------------------------------------------------------------------

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.game.is_none() || state.picking {
        let header = page_header("Workshop", "Choose a game".to_string(), Vec::new(), tokens);
        let body = game_picker(library, state.game, tokens);
        return column![header, scroll_body(body)].width(Length::Fill).height(Length::Fill).into();
    }
    if let Some(item_id) = state.detail {
        return detail_page(state, library, item_id, tokens);
    }
    let game_title = state
        .game
        .and_then(|id| library.game(id))
        .map(|game| game.name.clone())
        .unwrap_or_else(|| state.game_name.clone());
    let subtitle = format!("{game_title} · mods and collections from the community");

    let refresh = AnimatedButton::new(
        row![
            icon(icons::SYNC, 15.0, move |_t| theme::ON_SURFACE),
            text("Refresh").size(13).font(medium()),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(Message::Refresh)
    .style(quiet_style(tokens));
    let games = AnimatedButton::new(
        row![
            icon(icons::BACK, 15.0, move |_t| theme::ON_SURFACE),
            text("Games").size(13).font(medium()),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenGamePicker)
    .style(quiet_style(tokens));

    let header = page_header("Workshop", subtitle, vec![refresh.into(), games.into()], tokens);
    let body = match state.mode {
        Mode::Browse => browse_view(state, tokens),
        Mode::Subscribed => subscribed_view(state, tokens),
        Mode::Installed => installed_view(state, tokens),
    };
    let content = column![toolbar(state, tokens), body].spacing(16).width(Length::Fill);
    column![header, scroll_body(content.into())]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn page_header<'a>(
    title: &'static str,
    subtitle: String,
    actions: Vec<Element<'a, Message>>,
    _tokens: Tokens,
) -> Element<'a, Message> {
    let title_col = column![
        text(title).size(32).font(medium()),
        text(subtitle).size(14).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(2)
    .width(Length::Fill);
    let inner = container(
        row![title_col, row(actions).spacing(8).align_y(Alignment::Center)]
            .spacing(14)
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .max_width(1400.0)
    .padding(theme::padding4(24.0, 36.0, 12.0, 36.0));
    container(inner)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .into()
}

fn scroll_body<'a>(body: Element<'a, Message>) -> Element<'a, Message> {
    scrollable(
        container(body)
            .width(Length::Fill)
            .max_width(1400.0)
            .padding(theme::padding4(6.0, 36.0, 40.0, 36.0))
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style)
    .into()
}

// -- toolbar ------------------------------------------------------------------

fn toolbar<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let browse_active = state.mode == Mode::Browse;
    let subscribed_label = if state.subscribed_loaded {
        format!("Subscribed · {}", state.subscribed_ids.len())
    } else {
        "Subscribed".to_string()
    };
    let installed_label = if state.installed_loaded {
        format!("Installed · {}", state.installed.len())
    } else {
        "Installed".to_string()
    };
    let tabs = row![
        tab("Browse".to_string(), browse_active, Message::OpenBrowse, tokens),
        tab(
            subscribed_label,
            state.mode == Mode::Subscribed,
            Message::OpenSubscribed,
            tokens
        ),
        tab(
            installed_label,
            state.mode == Mode::Installed,
            Message::OpenInstalled,
            tokens
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if state.mode == Mode::Browse {
        row![
            tabs,
            theme::space(Length::Fill, Length::Shrink),
            container(search_field(state, tokens)).width(Length::Fixed(360.0)),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
    } else {
        row![tabs, theme::space(Length::Fill, Length::Shrink)]
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into()
    }
}

fn tab<'a>(label: String, active: bool, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label).size(13).font(medium()))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(pill_style(active, tokens))
        .into()
}

fn search_field<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search mods and collections", &state.search)
        .on_input(Message::SearchChanged)
        .on_submit(Message::SearchSubmit)
        .padding(theme::padding4(10.0, 40.0, 10.0, 40.0))
        .size(13)
        .width(Length::Fill)
        .style(theme::input_style::search(tokens));
    let search_icon = container(icon(icons::SEARCH, 16.0, theme::color::muted))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, 0.0, 0.0, 15.0))
        .align_y(Alignment::Center)
        .align_x(Alignment::Start);
    let mut layers: Vec<Element<'a, Message>> = vec![input.into(), search_icon.into()];
    if !state.search.is_empty() {
        let clear = AnimatedButton::new(icon(icons::CLOSE, 14.0, theme::color::muted))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::icon);
        layers.push(
            container(container(clear).padding(theme::padding4(0.0, 6.0, 0.0, 0.0)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::Center)
                .into(),
        );
    }
    stack(layers).width(Length::Fill).into()
}

// -- list views ---------------------------------------------------------------

fn browse_view<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let searching = state.submitted_query.is_some();
    let shown = state.items.len();
    let total = state.total.max(shown as u32);

    if searching {
        let query = state.submitted_query.clone().unwrap_or_default();
        let clear = AnimatedButton::new(text("Clear search").size(12).font(medium()))
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::text(tokens));
        children.push(
            row![
                text(format!("Results for “{query}”")).size(15).font(medium()),
                clear,
                theme::space(Length::Fill, Length::Shrink),
                text(count_label(total, state.list_loading)).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
        );
    } else {
        let mut chips: Vec<Element<'a, Message>> = Vec::new();
        for (sort, label) in [
            (WorkshopSort::Trend, "Popular"),
            (WorkshopSort::MostSubscribed, "Most subscribed"),
            (WorkshopSort::Recent, "Newest"),
            (WorkshopSort::Collections, "Collections"),
        ] {
            let active = state.sort == sort;
            chips.push(
                AnimatedButton::new(text(label).size(13).font(medium()))
                    .padding(theme::padding4(7.0, 14.0, 7.0, 14.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::SortChosen(sort))
                    .style(pill_style(active, tokens))
                    .into(),
            );
        }
        children.push(
            row![
                row(chips).spacing(8).align_y(Alignment::Center),
                theme::space(Length::Fill, Length::Shrink),
                text(count_label(total, state.list_loading)).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into(),
        );
    }

    let featured = if searching {
        None
    } else {
        state.items.iter().find(|item| item.is_collection())
    };
    if let Some(collection) = featured {
        children.push(featured_hero(state, collection, tokens));
    }

    if state.list_loading && state.items.is_empty() {
        children.push(loading("Loading the Workshop…", tokens));
    } else if let Some(error) = &state.list_error {
        children.push(error_box(error, "Try again", Message::RetryList, tokens));
    } else if state.items.is_empty() {
        let note = if searching {
            "No Workshop items match your search. Try another word."
        } else {
            "This game has no Workshop items to show."
        };
        children.push(empty_note(note, tokens));
    } else {
        let grid_items: Vec<&WorkshopItem> = state
            .items
            .iter()
            .filter(|item| featured.map(|hero| hero.id != item.id).unwrap_or(true))
            .collect();
        if !grid_items.is_empty() {
            children.push(item_grid(state, grid_items, tokens));
        }
        if shown < total as usize {
            children.push(load_more(state, shown, total, tokens));
        }
    }
    column(children).spacing(16).width(Length::Fill).into()
}

fn count_label(total: u32, loading: bool) -> String {
    if loading {
        String::new()
    } else if total == 1 {
        "1 item".to_string()
    } else {
        format!("{total} items")
    }
}

fn load_more<'a>(state: &'a State, shown: usize, total: u32, tokens: Tokens) -> Element<'a, Message> {
    let more: Element<'a, Message> = if state.list_loading_more {
        row![
            Spinner::new(15.0, tokens.on_primary())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Loading more…").size(13).font(medium()),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Load more").size(13).font(medium()).into()
    };
    let button = AnimatedButton::new(more)
        .padding(theme::padding4(9.0, 20.0, 9.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if state.list_loading_more { None } else { Some(Message::LoadMore) })
        .disabled(state.list_loading_more)
        .style(theme::button_style::filled(tokens));
    column![
        text(format!("Showing {shown} of {total} items"))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        button,
    ]
    .spacing(10)
    .align_x(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn featured_hero<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut layers: Vec<Element<'a, Message>> = Vec::new();
    layers.push(preview_slot(
        state,
        &item.preview_url,
        Length::Fill,
        HERO_HEIGHT,
        tokens,
        24.0,
    ));
    layers.push(
        container(theme::space(Length::Fill, Length::Fixed(HERO_HEIGHT)))
            .width(Length::Fill)
            .height(Length::Fixed(HERO_HEIGHT))
            .style(|_t: &Theme| container::Style {
                background: Some(hero_scrim()),
                border: Border {
                    radius: 24.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into(),
    );
    let label = container(
        text("FEATURED COLLECTION")
            .size(11)
            .font(medium())
            .style(text_color(Color::WHITE)),
    )
    .padding([4, 10])
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(Color { a: 0.55, ..Color::BLACK })),
        border: Border {
            radius: theme::PILL.into(),
            ..Border::default()
        },
        ..container::Style::default()
    });
    let meta = format!(
        "{} items · {} subscribers",
        item.children.len(),
        fmt_count(item.subscriptions)
    );
    let view_button = AnimatedButton::new(
        row![
            text("View collection").size(13).font(medium()),
            icon(icons::ARROW_RIGHT, 16.0, move |_t| tokens.on_primary()),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(9.0, 18.0, 9.0, 18.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenItem(item.id))
    .style(theme::button_style::filled(tokens));
    let content = container(
        column![
            label,
            text(item.title.clone())
                .size(30)
                .font(medium())
                .style(text_color(Color::WHITE))
                .width(Length::Fill),
            text(meta).size(13).style(text_color(theme::hex(0xE6E1E5))),
            container(view_button).padding(theme::padding4(8.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(8)
        .max_width(620.0)
        .width(Length::Fill)
        .align_x(Alignment::Start),
    )
    .width(Length::Fill)
    .height(Length::Fixed(HERO_HEIGHT))
    .padding(theme::padding4(22.0, 32.0, 22.0, 32.0))
    .align_y(Alignment::Start)
    .align_x(Alignment::Start);
    layers.push(content.into());
    stack(layers)
        .width(Length::Fill)
        .height(Length::Fixed(HERO_HEIGHT))
        .into()
}

fn hero_scrim() -> Background {
    use iced::gradient::Linear;
    use iced::Radians;
    let dark = Color {
        r: 0.04,
        g: 0.04,
        b: 0.05,
        a: 0.9,
    };
    let clear = Color {
        r: 0.04,
        g: 0.04,
        b: 0.05,
        a: 0.10,
    };
    Background::Gradient(iced::Gradient::Linear(
        Linear::new(Radians(std::f32::consts::FRAC_PI_2))
            .add_stop(0.0, dark)
            .add_stop(0.55, Color { a: 0.38, ..dark })
            .add_stop(1.0, clear),
    ))
}

fn subscribed_view<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let refresh = AnimatedButton::new(
        row![
            icon(icons::SYNC, 14.0, move |_t| theme::ON_SURFACE),
            text("Refresh").size(12).font(medium()),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if state.subscribed_loading {
        None
    } else {
        Some(Message::RetrySubscribed)
    })
    .disabled(state.subscribed_loading)
    .style(quiet_style(tokens));
    children.push(
        row![
            text("Subscribed items").size(15).font(medium()),
            text(if state.subscribed_loaded {
                format!("{} items", state.subscribed_ids.len())
            } else {
                String::new()
            })
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
            theme::space(Length::Fill, Length::Shrink),
            refresh,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );
    if let Some(error) = &state.subscribed_error {
        children.push(error_box(error, "Try again", Message::RetrySubscribed, tokens));
    } else if state.subscribed_loading && !state.subscribed_loaded {
        children.push(loading("Loading your subscriptions…", tokens));
    } else {
        let items: Vec<&WorkshopItem> = state
            .subscribed_order
            .iter()
            .filter_map(|id| state.known.get(id))
            .collect();
        if items.is_empty() {
            children.push(empty_note(
                "You are not subscribed to any Workshop items for this game. Press Subscribe on an item to add it here.",
                tokens,
            ));
        } else {
            children.push(item_grid(state, items, tokens));
        }
    }
    column(children).spacing(16).width(Length::Fill).into()
}

fn installed_view<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let app_label = state.game.map(|id| id.0.to_string()).unwrap_or_default();
    children.push(
        row![
            text("Installed items").size(15).font(medium()),
            text(if state.installed_loaded {
                format!("{} items", state.installed.len())
            } else {
                String::new()
            })
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
            theme::space(Length::Fill, Length::Shrink),
            text(format!("workshop/content/{app_label}/<item>"))
                .size(11)
                .font(iced::Font::MONOSPACE)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );
    if let Some(error) = &state.installed_error {
        children.push(error_box(error, "Try again", Message::OpenInstalled, tokens));
    }
    if !state.installed_loaded {
        children.push(loading("Reading the installed items…", tokens));
    } else if state.installed.is_empty() {
        children.push(empty_note(
            "No Workshop items are installed for this game yet. Open an item and press Download to install it.",
            tokens,
        ));
    } else {
        children.push(installed_grid(state, tokens));
    }
    column(children).spacing(16).width(Length::Fill).into()
}

// -- grids and cards ----------------------------------------------------------

fn columns_for(width: f32) -> usize {
    if width >= 920.0 {
        3
    } else if width >= 600.0 {
        2
    } else {
        1
    }
}

/// Height of a card preview: 16:9, like the concept.
fn card_image_height(width: f32, cols: usize) -> f32 {
    let cols = cols.max(1) as f32;
    let cell = ((width - GAP * (cols - 1.0)) / cols).max(120.0);
    (cell / 1.7778).round()
}

fn item_grid<'a>(state: &'a State, items: Vec<&'a WorkshopItem>, tokens: Tokens) -> Element<'a, Message> {
    responsive(move |size| {
        let cols = columns_for(size.width);
        let image_height = card_image_height(size.width, cols);
        let mut rows_out: Vec<Element<'a, Message>> = Vec::new();
        for chunk in items.chunks(cols) {
            let mut cells: Vec<Element<'a, Message>> = chunk
                .iter()
                .map(|item| container(item_card(state, item, tokens, image_height)).width(Length::Fill).into())
                .collect();
            while cells.len() < cols {
                cells.push(theme::space(Length::Fill, Length::Shrink).into());
            }
            rows_out.push(
                row(cells)
                    .spacing(GAP)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
            );
        }
        column(rows_out).spacing(GAP).width(Length::Fill).into()
    })
    .width(Length::Fill)
    .into()
}

fn installed_grid<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    responsive(move |size| {
        let cols = columns_for(size.width);
        let image_height = card_image_height(size.width, cols);
        let mut rows_out: Vec<Element<'a, Message>> = Vec::new();
        for chunk in state.installed.chunks(cols) {
            let mut cells: Vec<Element<'a, Message>> = chunk
                .iter()
                .map(|entry| container(installed_card(state, entry, tokens, image_height)).width(Length::Fill).into())
                .collect();
            while cells.len() < cols {
                cells.push(theme::space(Length::Fill, Length::Shrink).into());
            }
            rows_out.push(
                row(cells)
                    .spacing(GAP)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
            );
        }
        column(rows_out).spacing(GAP).width(Length::Fill).into()
    })
    .width(Length::Fill)
    .into()
}

fn item_card<'a>(
    state: &'a State,
    item: &'a WorkshopItem,
    tokens: Tokens,
    image_height: f32,
) -> Element<'a, Message> {
    let installed = state.installed_entry(item.id).is_some();
    let subscribed = state.subscribed_ids.contains(&item.id);
    let update = has_update(state, item);
    let download = state.current_download().filter(|download| download.item_id == item.id);

    let mut layers: Vec<Element<'a, Message>> = vec![preview_slot(
        state,
        &item.preview_url,
        Length::Fill,
        image_height,
        tokens,
        0.0,
    )];
    if let Some(badge_el) = card_badge(download, update, installed, subscribed, tokens) {
        layers.push(
            container(badge_el)
                .width(Length::Fill)
                .height(Length::Fixed(image_height))
                .padding(12)
                .align_x(Alignment::Start)
                .align_y(Alignment::Start)
                .into(),
        );
    }
    let image_stack = stack(layers)
        .width(Length::Fill)
        .height(Length::Fixed(image_height));
    let open_image = mouse_area(image_stack).on_press(Message::OpenItem(item.id));

    let title = mouse_area(
        container(text(item.title.clone()).size(17).font(medium()).width(Length::Fill)).width(Length::Fill),
    )
    .on_press(Message::OpenItem(item.id));

    let mut meta: Vec<String> = Vec::new();
    let updated = format_date(item.time_updated);
    if !updated.is_empty() {
        meta.push(format!("Updated {updated}"));
    } else {
        let created = format_date(item.time_created);
        if !created.is_empty() {
            meta.push(format!("Added {created}"));
        }
    }
    if item.file_size > 0 {
        meta.push(fmt_disk_bytes(item.file_size));
    }

    let mut body: Vec<Element<'a, Message>> = vec![title.into()];
    if !meta.is_empty() {
        body.push(
            row![
                icon(icons::CLOCK, 13.0, move |_t| theme::ON_SURFACE_VARIANT),
                text(meta.join(" · "))
                    .size(12)
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
        );
    }

    let mut tags: Vec<Element<'a, Message>> = Vec::new();
    if item.is_collection() {
        tags.push(chip("Collection", Role::Accent, tokens));
    }
    for tag in item.tags.iter().take(3) {
        tags.push(chip(tag.clone(), Role::Neutral, tokens));
    }
    if !tags.is_empty() {
        body.push(
            FlowRow::new(tags, 6.0)
                .line_spacing(6.0)
                .width(Length::Fill)
                .into(),
        );
    }

    if let Some(download) = download {
        body.push(download_progress(download, tokens));
    }

    let subscribers = row![
        icon(icons::USERS, 14.0, move |_t| theme::ON_SURFACE_VARIANT),
        text(format!("{} subscribers", fmt_count(item.subscriptions)))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    body.push(
        row![
            subscribers,
            theme::space(Length::Fill, Length::Shrink),
            card_action(state, item, download, subscribed, tokens),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );

    let info = container(column(body).spacing(10).width(Length::Fill))
        .width(Length::Fill)
        .padding(16);
    container(column![open_image, info].spacing(0).width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(card_style())
        .into()
}

fn card_badge<'a>(
    download: Option<&DownloadUi>,
    update: bool,
    installed: bool,
    subscribed: bool,
    tokens: Tokens,
) -> Option<Element<'a, Message>> {
    if let Some(download) = download {
        let label = if download.preparing || download.bytes_total == 0 {
            "Downloading…".to_string()
        } else {
            let percent = (download.fraction() * 100.0).floor() as u32;
            if download.paused {
                format!("Paused · {percent}%")
            } else {
                format!("Downloading · {percent}%")
            }
        };
        return Some(badge(label, Role::Accent, Some(icons::DOWNLOADS), tokens));
    }
    if update {
        return Some(badge("Update available", Role::Warning, Some(icons::WARNING), tokens));
    }
    if installed {
        return Some(badge("Installed", Role::Success, Some(icons::CHECK), tokens));
    }
    if subscribed {
        return Some(badge("Subscribed", Role::Accent, Some(icons::CHECK), tokens));
    }
    None
}

fn card_action<'a>(
    state: &'a State,
    item: &'a WorkshopItem,
    download: Option<&DownloadUi>,
    subscribed: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    if let Some(download) = download {
        if download.paused {
            return AnimatedButton::new(
                row![
                    icon(icons::PLAY, 13.0, move |_t| tokens.on_primary()),
                    text("Resume").size(12).font(medium()),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::ResumeDownload)
            .style(theme::button_style::filled(tokens))
            .into();
        }
        if download.preparing {
            return AnimatedButton::new(text("Cancel").size(12).font(medium()))
                .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::CancelDownload)
                .style(theme::button_style::filled(tokens))
                .into();
        }
        return AnimatedButton::new(
            row![
                icon(icons::PAUSE, 13.0, move |_t| tokens.on_secondary_container()),
                text("Pause").size(12).font(medium()),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press(Message::PauseDownload)
        .style(theme::button_style::tonal(tokens))
        .into();
    }
    let busy = state.subscription_busy == Some(item.id);
    if state.installed_entry(item.id).is_some() && !subscribed {
        return AnimatedButton::new(
            row![
                icon(icons::CHECK, 13.0, move |_t| tokens.on_secondary_container()),
                text("Installed").size(12).font(medium()),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(7.0, 14.0, 7.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(Message::OpenItem(item.id))
        .style(theme::button_style::tonal(tokens))
        .into();
    }
    if subscribed {
        return AnimatedButton::new(
            row![
                icon(icons::CHECK, 13.0, move |_t| tokens.on_secondary_container()),
                text("Subscribed").size(12).font(medium()),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(7.0, 14.0, 7.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if busy { None } else { Some(Message::Unsubscribe(item.id)) })
        .disabled(busy)
        .style(theme::button_style::tonal(tokens))
        .into();
    }
    AnimatedButton::new(
        row![
            icon(icons::PLUS, 13.0, move |_t| tokens.on_primary()),
            text(if busy { "…" } else { "Subscribe" }).size(12).font(medium()),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(7.0, 14.0, 7.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy { None } else { Some(Message::Subscribe(item.id)) })
    .disabled(busy)
    .style(theme::button_style::filled(tokens))
    .into()
}

fn download_progress<'a>(download: &DownloadUi, tokens: Tokens) -> Element<'a, Message> {
    let percent = (download.fraction() * 100.0).floor() as u32;
    let line = if download.paused {
        format!("Paused · {percent}% · {} of {}", fmt_disk_bytes(download.bytes_done), fmt_disk_bytes(download.bytes_total))
    } else if download.preparing || download.bytes_total == 0 {
        "Preparing download…".to_string()
    } else {
        format!(
            "Downloading… {percent}% · {} of {}",
            fmt_disk_bytes(download.bytes_done),
            fmt_disk_bytes(download.bytes_total)
        )
    };
    column![
        progress_bar(0.0..=1.0, download.fraction())
            .length(Length::Fill)
            .girth(6.0)
            .style(theme::progress_style(tokens)),
        text(line).size(11).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(5)
    .width(Length::Fill)
    .into()
}

fn installed_card<'a>(
    state: &'a State,
    entry: &'a InstalledWorkshopItem,
    tokens: Tokens,
    image_height: f32,
) -> Element<'a, Message> {
    let known = state.known.get(&entry.item_id);
    let title = known
        .map(|item| item.title.clone())
        .unwrap_or_else(|| format!("Workshop item {}", entry.item_id));
    let update = known.map(|item| has_update(state, item)).unwrap_or(false);
    let preview_url = known.map(|item| item.preview_url.clone()).unwrap_or_default();

    let mut layers: Vec<Element<'a, Message>> = vec![preview_slot(
        state,
        &preview_url,
        Length::Fill,
        image_height,
        tokens,
        0.0,
    )];
    layers.push(
        container(badge("Installed", Role::Success, Some(icons::CHECK), tokens))
            .width(Length::Fill)
            .height(Length::Fixed(image_height))
            .padding(10)
            .align_x(Alignment::Start)
            .align_y(Alignment::Start)
            .into(),
    );
    if update {
        layers.push(
            container(badge("Update available", Role::Warning, Some(icons::WARNING), tokens))
                .width(Length::Fill)
                .height(Length::Fixed(image_height))
                .padding(10)
                .align_x(Alignment::Start)
                .align_y(Alignment::End)
                .into(),
        );
    }
    let image_stack = stack(layers)
        .width(Length::Fill)
        .height(Length::Fixed(image_height));
    let open = mouse_area(image_stack).on_press(Message::OpenItem(entry.item_id));
    let title_el = mouse_area(
        container(text(title).size(17).font(medium()).width(Length::Fill)).width(Length::Fill),
    )
    .on_press(Message::OpenItem(entry.item_id));

    let mut meta: Vec<String> = vec![format!("{} on disk", fmt_disk_bytes(entry.size))];
    let updated = format_date(entry.time_updated);
    if !updated.is_empty() {
        meta.push(format!("Updated {updated}"));
    }
    let removing = state.removing == Some(entry.item_id);
    let remove_content: Element<'a, Message> = if removing {
        row![
            Spinner::new(13.0, tokens.on_secondary_container())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Removing…").size(12).font(medium()),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Remove").size(12).font(medium()).into()
    };
    let details = AnimatedButton::new(text("Details").size(12).font(medium()))
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press(Message::OpenItem(entry.item_id))
        .style(theme::button_style::filled(tokens));
    let remove = AnimatedButton::new(remove_content)
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if removing || state.removing.is_some() {
            None
        } else {
            Some(Message::Remove(entry.item_id))
        })
        .disabled(removing || state.removing.is_some())
        .style(theme::button_style::tonal(tokens));

    let info = container(
        column![
            title_el,
            text(meta.join(" · "))
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
            row![details, theme::space(Length::Fill, Length::Shrink), remove]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(16);
    container(column![open, info].spacing(0).width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(card_style())
        .into()
}

// -- item page ----------------------------------------------------------------

fn detail_page<'a>(
    state: &'a State,
    library: &'a library::State,
    item_id: u64,
    tokens: Tokens,
) -> Element<'a, Message> {
    let game_title = state
        .game
        .and_then(|id| library.game(id))
        .map(|game| game.name.clone())
        .unwrap_or_else(|| state.game_name.clone());
    let known = state.known.get(&item_id);

    let back = AnimatedButton::new(
        row![
            icon(icons::BACK, 16.0, move |_t| tokens.on_secondary_container()),
            text("Back to Workshop").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 15.0, 8.0, 15.0))
    .clip_radius(theme::PILL)
    .on_press(Message::Back)
    .style(theme::button_style::tonal(tokens));

    let crumbs = match known {
        Some(item) => format!("Workshop  /  {game_title}  /  {}", item.title),
        None => format!("Workshop  /  {game_title}  /  Item {item_id}"),
    };
    let mut top: Vec<Element<'a, Message>> = vec![
        back.into(),
        text(crumbs)
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .width(Length::Fill)
            .into(),
    ];
    if let Some(item) = known {
        let open = AnimatedButton::new(
            row![
                icon(icons::EXTERNAL, 15.0, move |_t| tokens.on_secondary_container()),
                text("Open in Steam").size(13).font(medium()),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(8.0, 15.0, 8.0, 15.0))
        .clip_radius(theme::PILL)
        .on_press(Message::OpenUrl(item.page_url()))
        .style(theme::button_style::tonal(tokens));
        top.push(open.into());
    }
    let topbar = row(top)
        .spacing(14)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    let content: Element<'a, Message> = match known {
        Some(item) => detail_content(state, library, item, tokens),
        None => detail_fallback(state, item_id, tokens),
    };
    let page = column![topbar, content].spacing(18).width(Length::Fill);
    scroll_body(page.into())
}

fn detail_fallback<'a>(state: &'a State, item_id: u64, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if let Some(entry) = state.installed_entry(item_id) {
        children.push(
            text(format!(
                "Installed · {} on disk. The description is not loaded yet.",
                fmt_disk_bytes(entry.size)
            ))
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
        );
        children.push(
            row![
                AnimatedButton::new(text("Load details").size(13).font(medium()))
                    .padding(theme::padding4(9.0, 18.0, 9.0, 18.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::RetryDetails(item_id))
                    .style(theme::button_style::filled(tokens)),
                remove_action(state, item_id, tokens),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    } else if state.details_requested.contains(&item_id) {
        children.push(loading("Loading the Workshop item…", tokens));
    } else {
        children.push(
            text("The details of this item could not be loaded. Press Load details to try again.")
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
        children.push(
            AnimatedButton::new(text("Load details").size(13).font(medium()))
                .padding(theme::padding4(9.0, 18.0, 9.0, 18.0))
                .clip_radius(theme::PILL)
                .on_press(Message::RetryDetails(item_id))
                .style(theme::button_style::filled(tokens))
                .into(),
        );
    }
    container(column(children).spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(20)
        .style(card_style())
        .into()
}

fn remove_action<'a>(state: &'a State, item_id: u64, tokens: Tokens) -> Element<'a, Message> {
    let removing = state.removing == Some(item_id);
    let content: Element<'a, Message> = if removing {
        row![
            Spinner::new(14.0, tokens.on_secondary_container())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Removing…").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            icon(icons::TRASH, 15.0, move |_t| tokens.on_secondary_container()),
            text("Remove from disk").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into()
    };
    AnimatedButton::new(content)
        .padding(theme::padding4(9.0, 16.0, 9.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if removing || state.removing.is_some() {
            None
        } else {
            Some(Message::Remove(item_id))
        })
        .disabled(removing || state.removing.is_some())
        .style(theme::button_style::tonal(tokens))
        .into()
}

fn detail_content<'a>(
    state: &'a State,
    library: &'a library::State,
    item: &'a WorkshopItem,
    tokens: Tokens,
) -> Element<'a, Message> {
    let urls = preview_urls(item);
    let selected = state.gallery.min(urls.len().saturating_sub(1));
    let main_url = urls.get(selected).cloned().unwrap_or_default();
    let app_id = state.game.unwrap_or(AppId(item.app_id));

    let installed = state.installed_entry(item.id).is_some();
    let subscribed = state.subscribed_ids.contains(&item.id);
    let update = has_update(state, item);

    // Badges and tags above the title.
    let mut tags: Vec<Element<'a, Message>> = Vec::new();
    if item.is_collection() {
        tags.push(chip("Collection", Role::Accent, tokens));
    }
    for tag in item.tags.iter().take(4) {
        tags.push(chip(tag.clone(), Role::Neutral, tokens));
    }
    if installed {
        tags.push(badge("Installed", Role::Success, Some(icons::CHECK), tokens));
    }
    if update {
        tags.push(badge("Update available", Role::Warning, Some(icons::WARNING), tokens));
    }
    if subscribed {
        tags.push(badge("Subscribed", Role::Accent, Some(icons::CHECK), tokens));
    }
    let mut head: Vec<Element<'a, Message>> = Vec::new();
    if !tags.is_empty() {
        head.push(
            FlowRow::new(tags, 6.0)
                .line_spacing(6.0)
                .width(Length::Fill)
                .into(),
        );
    }
    head.push(
        text(item.title.clone())
            .size(36)
            .font(medium())
            .width(Length::Fill)
            .into(),
    );
    let mut meta_parts: Vec<String> = Vec::new();
    let updated = format_date(item.time_updated);
    if !updated.is_empty() {
        meta_parts.push(format!("Updated {updated}"));
    }
    if item.file_size > 0 {
        meta_parts.push(fmt_disk_bytes(item.file_size));
    }
    meta_parts.push(format!("{} subscribers", fmt_count(item.subscriptions)));
    meta_parts.push(format!("Item {}", item.id));
    head.push(
        text(meta_parts.join(" · "))
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .width(Length::Fill)
            .into(),
    );
    let title_block = column(head).spacing(8).width(Length::Fill);

    let selected_index = selected;
    let layout = responsive(move |size| {
        let left = detail_left(state, item, &urls, selected_index, &main_url, tokens);
        let right = detail_right(state, library, item, app_id, tokens);
        if size.width < 920.0 {
            column![left, right].spacing(14).width(Length::Fill).into()
        } else {
            row![
                container(left).width(Length::Fill),
                container(right).width(Length::Fixed(SIDE_WIDTH)),
            ]
            .spacing(20)
            .align_y(Alignment::Start)
            .width(Length::Fill)
            .into()
        }
    })
    .width(Length::Fill);

    let mut children: Vec<Element<'a, Message>> = vec![title_block.into(), layout.into()];
    if let Some(more) = more_like(state, item, tokens) {
        children.push(more);
    }
    children.push(comments_section(state, item, tokens));
    column(children).spacing(22).width(Length::Fill).into()
}

fn preview_urls(item: &WorkshopItem) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    if !item.preview_url.trim().is_empty() {
        urls.push(item.preview_url.trim().to_string());
    }
    for url in &item.previews {
        let url = url.trim();
        if !url.is_empty() && !urls.iter().any(|known| known == url) {
            urls.push(url.to_string());
        }
    }
    urls.truncate(MAX_DETAIL_PREVIEWS);
    urls
}

fn detail_left<'a>(
    state: &'a State,
    item: &'a WorkshopItem,
    urls: &[String],
    selected: usize,
    main_url: &str,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut left: Vec<Element<'a, Message>> = Vec::new();

    let main_for_layout = main_url.to_string();
    let big = responsive(move |size| {
        let height = (size.width / 1.824).clamp(240.0, 540.0);
        preview_slot(state, &main_for_layout, Length::Fill, height, tokens, 24.0)
    })
    .width(Length::Fill);
    left.push(big.into());

    if urls.len() > 1 {
        let mut thumbs: Vec<Element<'a, Message>> = Vec::new();
        for (index, url) in urls.iter().enumerate().take(4) {
            let active = index == selected;
            let thumb_url = url.clone();
            let thumb_image = responsive(move |size| {
                let height = (size.width / 1.7778).max(56.0);
                preview_slot(state, &thumb_url, Length::Fill, height, tokens, 8.0)
            })
            .width(Length::Fill);
            let thumb = AnimatedButton::new(thumb_image)
                .width(Length::Fill)
                .padding(2)
                .clip_radius(12.0)
                .on_press(Message::GallerySelect(index))
                .style(move |_t: &Theme, _status: button::Status| button::Style {
                    background: None,
                    border: Border {
                        color: if active { tokens.primary() } else { Color::TRANSPARENT },
                        width: 2.0,
                        radius: 12.0.into(),
                    },
                    ..button::Style::default()
                });
            thumbs.push(thumb.into());
        }
        left.push(row(thumbs).spacing(10).width(Length::Fill).into());
    }

    let about_title = if item.is_collection() {
        "About this collection"
    } else {
        "About this mod"
    };
    let mut about: Vec<Element<'a, Message>> = vec![text(about_title).size(20).font(medium()).into()];
    if item.description.trim().is_empty() {
        about.push(
            text("This item has no description.")
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    } else {
        about.push(
            text(shorten(&item.description, MAX_DESCRIPTION_CHARS))
                .size(15)
                .style(text_color(theme::hex(0xCFCAD2)))
                .width(Length::Fill)
                .into(),
        );
    }
    left.push(
        container(column(about).spacing(14).width(Length::Fill))
            .width(Length::Fill)
            .padding(24)
            .style(card_style())
            .into(),
    );

    if item.is_collection() && !item.children.is_empty() {
        let mut cards: Vec<Element<'a, Message>> = Vec::new();
        for child in &item.children {
            let child_item = state.known.get(child);
            let title = child_item
                .map(|known| known.title.clone())
                .unwrap_or_else(|| format!("Workshop item {child}"));
            let meta = child_item
                .map(|known| format!("{} subscribers", fmt_count(known.subscriptions)))
                .unwrap_or_default();
            let content = column![
                text(title).size(13).font(medium()).width(Length::Fixed(230.0)),
                text(meta)
                    .size(11)
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(2);
            cards.push(
                AnimatedButton::new(content)
                    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                    .clip_radius(14.0)
                    .on_press(Message::OpenItem(*child))
                    .style(theme::button_style::tonal(tokens))
                    .into(),
            );
        }
        left.push(
            container(
                column![
                    text(format!("Items in this collection ({})", item.children.len()))
                        .size(18)
                        .font(medium()),
                    FlowRow::new(cards, 8.0)
                        .line_spacing(8.0)
                        .width(Length::Fill),
                ]
                .spacing(12)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(18.0, 20.0, 18.0, 20.0))
            .style(card_style())
            .into(),
        );
    }

    column(left).spacing(16).width(Length::Fill).into()
}

fn detail_right<'a>(
    state: &'a State,
    library: &'a library::State,
    item: &'a WorkshopItem,
    app_id: AppId,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut side: Vec<Element<'a, Message>> = vec![action_panel(state, library, item, app_id, tokens)];
    if let Some(parent) = state
        .known
        .values()
        .find(|known| known.id != item.id && known.is_collection() && known.children.contains(&item.id))
    {
        side.push(collection_card(parent, tokens));
    }
    column(side).spacing(16).width(Length::Fill).into()
}

fn collection_card<'a>(parent: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let meta = format!(
        "{} mods · {} subscribers",
        parent.children.len(),
        fmt_count(parent.subscriptions)
    );
    let view = AnimatedButton::new(
        row![
            text("View collection").size(13).font(medium()),
            icon(icons::ARROW_RIGHT, 15.0, move |_t| tokens.on_secondary_container()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(9.0, 14.0, 9.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenItem(parent.id))
    .style(theme::button_style::tonal(tokens));
    container(
        column![
            text("PART OF A COLLECTION")
                .size(11)
                .font(medium())
                .style(text_color(theme::ON_SURFACE_VARIANT)),
            text(parent.title.clone()).size(16).font(medium()),
            text(meta)
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
            container(view).padding(theme::padding4(6.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(7)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(20)
    .style(card_style())
    .into()
}

fn action_panel<'a>(
    state: &'a State,
    library: &'a library::State,
    item: &'a WorkshopItem,
    app_id: AppId,
    tokens: Tokens,
) -> Element<'a, Message> {
    let installed_entry = state.installed_entry(item.id);
    let subscribed = state.subscribed_ids.contains(&item.id);
    let update = has_update(state, item);
    let download = state.current_download().filter(|download| download.item_id == item.id);
    let game_installed = game_installed(library, app_id);
    let downloadable = item.manifest_id != 0 || !item.legacy_url.trim().is_empty();
    let collection = item.file_type == 2 && !item.children.is_empty();

    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let copy_badge = if update && installed_entry.is_some() {
        badge("Update available", Role::Warning, Some(icons::WARNING), tokens)
    } else if installed_entry.is_some() {
        badge("Installed", Role::Success, Some(icons::CHECK), tokens)
    } else if subscribed {
        badge("Subscribed", Role::Accent, Some(icons::CHECK), tokens)
    } else {
        badge("Not installed", Role::Neutral, None, tokens)
    };
    children.push(
        row![
            text("Your copy")
                .size(12)
                .font(medium())
                .style(text_color(theme::ON_SURFACE_VARIANT)),
            theme::space(Length::Fill, Length::Shrink),
            copy_badge,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );

    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    let has_download_button = download.is_none() && game_installed && downloadable;
    if let Some(download) = download {
        children.push(download_progress(download, tokens));
        if download.paused {
            buttons.push(
                AnimatedButton::new(
                    row![
                        icon(icons::PLAY, 15.0, move |_t| tokens.on_primary()),
                        text("Resume download").size(13).font(medium()),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press(Message::ResumeDownload)
                .style(theme::button_style::filled(tokens))
                .into(),
            );
        } else if !download.preparing {
            buttons.push(
                AnimatedButton::new(
                    row![
                        icon(icons::PAUSE, 15.0, move |_t| tokens.on_secondary_container()),
                        text("Pause download").size(13).font(medium()),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press(Message::PauseDownload)
                .style(theme::button_style::tonal(tokens))
                .into(),
            );
        }
        buttons.push(
            AnimatedButton::new(text("Cancel download").size(13).font(medium()))
                .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press(Message::CancelDownload)
                .style(theme::button_style::tonal(tokens))
                .into(),
        );
    } else if has_download_button {
        let label = match installed_entry {
            Some(entry) if item.manifest_id != 0 && entry.manifest_id != item.manifest_id => "Update now",
            Some(_) => "Reinstall",
            None => "Download",
        };
        let disabled = state.any_download().is_some();
        buttons.push(
            AnimatedButton::new(
                row![
                    icon(icons::DOWNLOADS, 16.0, move |_t| tokens.on_primary()),
                    text(label).size(13).font(medium()),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if disabled { None } else { Some(Message::Download(item.id)) })
            .disabled(disabled)
            .style(theme::button_style::filled(tokens))
            .into(),
        );
    }

    let collection_has_primary = collection && !subscribed && installed_entry.is_none();
    if collection {
        let busy = state.collection_busy;
        let content: Element<'a, Message> = if busy {
            row![
                Spinner::new(14.0, tokens.on_secondary_container())
                    .track_visible(false)
                    .thickness(2.0)
                    .view(),
                text("Subscribing…").size(13).font(medium()),
            ]
            .spacing(7)
            .align_y(Alignment::Center)
            .into()
        } else {
            text(format!("Subscribe to all ({})", item.children.len()))
                .size(13)
                .font(medium())
                .into()
        };
        let mut button = AnimatedButton::new(content)
            .width(Length::Fill)
            .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if busy { None } else { Some(Message::SubscribeCollection(item.id)) })
            .disabled(busy);
        if collection_has_primary {
            button = button.style(theme::button_style::filled(tokens));
        } else {
            button = button.style(theme::button_style::tonal(tokens));
        }
        buttons.push(button.into());
    }

    let busy_sub = state.subscription_busy == Some(item.id);
    let sub_label = if busy_sub {
        "Working…"
    } else if subscribed {
        "Unsubscribe"
    } else {
        "Subscribe"
    };
    let sub_filled = download.is_none() && !has_download_button && !(collection && !subscribed);
    let sub_fg = if sub_filled {
        tokens.on_primary()
    } else {
        tokens.on_secondary_container()
    };
    let sub_icon = if subscribed { icons::HEART_FILLED } else { icons::HEART };
    let mut sub_button = AnimatedButton::new(
        row![
            icon(sub_icon, 16.0, move |_t| sub_fg),
            text(sub_label).size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy_sub {
        None
    } else {
        Some(if subscribed {
            Message::Unsubscribe(item.id)
        } else {
            Message::Subscribe(item.id)
        })
    })
    .disabled(busy_sub);
    if sub_filled {
        sub_button = sub_button.style(theme::button_style::filled(tokens));
    } else {
        sub_button = sub_button.style(theme::button_style::tonal(tokens));
    }
    buttons.push(sub_button.into());

    if installed_entry.is_some() {
        buttons.push(remove_action(state, item.id, tokens));
    }

    let voted_up = state.votes.get(&item.id).copied().unwrap_or(false);
    let voting = state.voting == Some(item.id);
    let vote_label = if voted_up {
        format!("Voted up · {}", fmt_count(item.votes_up))
    } else {
        format!("Vote up · {}", fmt_count(item.votes_up))
    };
    buttons.push(
        AnimatedButton::new(
            row![
                icon(
                    icons::THUMB_UP,
                    15.0,
                    move |_t| if voted_up {
                        tokens.on_secondary_container()
                    } else {
                        theme::ON_SURFACE_VARIANT
                    }
                ),
                text(vote_label).size(13).font(medium()),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if voting { None } else { Some(Message::Vote(item.id, true)) })
        .disabled(voting)
        .style(theme::button_style::tonal(tokens))
        .into(),
    );

    children.push(
        column(buttons)
            .spacing(8)
            .width(Length::Fill)
            .into(),
    );

    if let Some((_, error)) = state.download_error.as_ref().filter(|(id, _)| *id == item.id) {
        children.push(
            container(
                text(error.clone())
                    .size(12)
                    .style(text_color(theme::ERROR))
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::with_alpha(theme::ERROR, 0.10))),
                border: Border {
                    radius: 10.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into(),
        );
    }

    if !game_installed {
        let game_title = library
            .game(app_id)
            .map(|game| game.name.clone())
            .unwrap_or_else(|| "this game".to_string());
        let note = match library.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Running) | Some(InstallStatus::Launching) => {
                "Stop the game first. Workshop items are downloaded while the game is not running."
                    .to_string()
            }
            Some(InstallStatus::Installing { .. })
            | Some(InstallStatus::Paused { .. })
            | Some(InstallStatus::Updating { .. })
            | Some(InstallStatus::Verifying { .. })
            | Some(InstallStatus::Queued) => {
                "Wait until the game is fully installed. Then you can download Workshop items for it."
                    .to_string()
            }
            _ => format!(
                "Install {game_title} first. Workshop items go into the game's library folder."
            ),
        };
        children.push(
            text(note)
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    } else if !downloadable {
        children.push(
            text("This Workshop item has no downloadable content.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }

    children.push(divider());
    for (label, value) in [
        ("Subscribers", fmt_count(item.subscriptions)),
        ("Favorites", fmt_count(item.favorited)),
        ("Rating", rating_label(item)),
        (
            "Size",
            if item.file_size > 0 {
                fmt_disk_bytes(item.file_size)
            } else {
                "—".to_string()
            },
        ),
        ("Updated", date_or_dash(item.time_updated)),
        ("Created", date_or_dash(item.time_created)),
    ] {
        children.push(fact_row(label, value, tokens));
    }
    children.push(divider());
    children.push(
        text("WORKSHOP ITEM")
            .size(11)
            .font(medium())
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    );
    children.push(
        text(item.id.to_string())
            .size(13)
            .font(iced::Font::MONOSPACE)
            .into(),
    );

    container(column(children).spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(24)
        .style(card_style())
        .into()
}

fn fact_row<'a>(label: &'static str, value: String, _tokens: Tokens) -> Element<'a, Message> {
    row![
        text(label)
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        text(value).size(13).font(medium()),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn divider<'a>() -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider)
        .into()
}

fn rating_label(item: &WorkshopItem) -> String {
    let total = item.votes_up.saturating_add(item.votes_down);
    if total == 0 {
        "No votes yet".to_string()
    } else {
        let percent = ((item.votes_up as f64 / total as f64) * 100.0).round() as u32;
        format!("{percent}% · {} votes", fmt_count(total))
    }
}

fn date_or_dash(unix: u32) -> String {
    let text = format_date(unix);
    if text.is_empty() {
        "—".to_string()
    } else {
        text
    }
}

// -- more like this -----------------------------------------------------------

fn more_like<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Option<Element<'a, Message>> {
    let suggestions: Vec<&WorkshopItem> = state
        .items
        .iter()
        .filter(|other| other.id != item.id)
        .take(4)
        .collect();
    if suggestions.is_empty() {
        return None;
    }
    let heading = row![
        text("More like this").size(20).font(medium()),
        text("Mods that pair well with this one")
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let grid = responsive(move |size| {
        let cols = if size.width >= 980.0 {
            4
        } else if size.width >= 640.0 {
            2
        } else {
            1
        };
        let mut rows_out: Vec<Element<'a, Message>> = Vec::new();
        for chunk in suggestions.chunks(cols) {
            let mut cells: Vec<Element<'a, Message>> = chunk
                .iter()
                .map(|other| container(mini_card(state, other, tokens)).width(Length::Fill).into())
                .collect();
            while cells.len() < cols {
                cells.push(theme::space(Length::Fill, Length::Shrink).into());
            }
            rows_out.push(
                row(cells)
                    .spacing(14)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
            );
        }
        column(rows_out).spacing(14).width(Length::Fill).into()
    })
    .width(Length::Fill);
    Some(
        column![heading, grid]
            .spacing(12)
            .width(Length::Fill)
            .into(),
    )
}

fn mini_card<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut meta: Vec<String> = vec![format!("{} subscribers", fmt_count(item.subscriptions))];
    if item.file_size > 0 {
        meta.push(fmt_disk_bytes(item.file_size));
    }
    let url = item.preview_url.clone();
    let image = responsive(move |size| {
        let height = (size.width / 1.7778).max(80.0);
        preview_slot(state, &url, Length::Fill, height, tokens, 16.0)
    })
    .width(Length::Fill);
    let card = column![
        image,
        text(item.title.clone())
            .size(15)
            .font(medium())
            .width(Length::Fill),
        text(meta.join(" · "))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    mouse_area(card)
        .on_press(Message::OpenItem(item.id))
        .into()
}

// -- comments -----------------------------------------------------------------

fn comments_section<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let count = state
        .comments
        .as_ref()
        .map(|comments| comments.total.max(comments.comments.len() as u32));
    let mut heading: Vec<Element<'a, Message>> = vec![text("Comments").size(20).font(medium()).into()];
    if let Some(total) = count {
        heading.push(
            container(text(fmt_count(total)).size(11).font(medium()))
                .padding([3, 8])
                .style(theme::chip_style(Role::Neutral, tokens))
                .into(),
        );
    }
    heading.push(theme::space(Length::Fill, Length::Shrink).into());
    if state.comments.is_some() {
        heading.push(
            AnimatedButton::new(text("Refresh").size(12).font(medium()))
                .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press_maybe(if state.comments_loading {
                    None
                } else {
                    Some(Message::LoadComments(item.id))
                })
                .disabled(state.comments_loading)
                .style(quiet_style(tokens))
                .into(),
        );
    }
    let mut children: Vec<Element<'a, Message>> = vec![
        row(heading)
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into(),
    ];

    if state.comments_loading && state.comments.is_none() {
        children.push(loading("Loading comments…", tokens));
        return column(children).spacing(14).width(Length::Fill).into();
    }
    if let Some(error) = &state.comments_error {
        if state.comments.is_none() {
            children.push(error_box(error, "Try again", Message::LoadComments(item.id), tokens));
            return column(children).spacing(14).width(Length::Fill).into();
        }
    }
    let Some(comments) = state.comments.as_ref() else {
        children.push(
            AnimatedButton::new(text("Load comments").size(13).font(medium()))
                .padding(theme::padding4(9.0, 16.0, 9.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press(Message::LoadComments(item.id))
                .style(theme::button_style::tonal(tokens))
                .into(),
        );
        return column(children).spacing(14).width(Length::Fill).into();
    };

    if comments.can_post {
        let can_post = !state.comment_draft.trim().is_empty() && !state.comment_posting;
        let input = text_input("Write a comment…", &state.comment_draft)
            .on_input(Message::CommentDraftChanged)
            .on_submit(Message::PostComment)
            .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
            .size(13)
            .width(Length::Fill)
            .style(theme::input_style::normal(tokens));
        let post = AnimatedButton::new(
            text(if state.comment_posting { "Posting…" } else { "Post" })
                .size(13)
                .font(medium()),
        )
        .padding(theme::padding4(11.0, 22.0, 11.0, 22.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if can_post { Some(Message::PostComment) } else { None })
        .disabled(!can_post)
        .style(theme::button_style::filled(tokens));
        children.push(
            row![input, post]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into(),
        );
    } else {
        children.push(
            text("You cannot post comments on this item.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }

    if comments.comments.is_empty() {
        children.push(
            text("No comments yet.")
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    } else {
        for comment in &comments.comments {
            let avatar = container(icon(icons::USER, 15.0, move |_t| tokens.on_primary_container()))
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_t: &Theme| container::Style {
                    background: Some(Background::Color(tokens.primary_container())),
                    border: Border {
                        radius: 16.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                });
            let mut top: Vec<Element<'a, Message>> = vec![
                avatar.into(),
                column![
                    text(format!("Steam user {}", comment.author))
                        .size(13)
                        .font(medium()),
                    text(format_date(comment.timestamp))
                        .size(12)
                        .style(text_color(theme::ON_SURFACE_VARIANT)),
                ]
                .spacing(1)
                .into(),
                theme::space(Length::Fill, Length::Shrink).into(),
            ];
            if comment.upvotes != 0 {
                top.push(
                    container(
                        text(format!("+{}", comment.upvotes))
                            .size(11)
                            .font(medium()),
                    )
                    .padding([3, 8])
                    .style(theme::chip_style(Role::Accent, tokens))
                    .into(),
                );
            }
            let card = column![
                row(top)
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                text(comment.text.clone())
                    .size(14)
                    .style(text_color(theme::hex(0xD5D0D8)))
                    .width(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill);
            children.push(
                container(card)
                    .width(Length::Fill)
                    .padding(theme::padding4(16.0, 20.0, 16.0, 20.0))
                    .style(card_style())
                    .into(),
            );
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

// -- game picker --------------------------------------------------------------

fn game_picker<'a>(library: &'a library::State, current: Option<AppId>, tokens: Tokens) -> Element<'a, Message> {
    let mut installed: Vec<&crate::data::model::Game> = Vec::new();
    let mut others: Vec<&crate::data::model::Game> = Vec::new();
    for game in library.games() {
        match game.status {
            InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running => installed.push(game),
            _ => others.push(game),
        }
    }
    let by_name =
        |a: &&crate::data::model::Game, b: &&crate::data::model::Game| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    installed.sort_by(by_name);
    others.sort_by(by_name);
    let mut children: Vec<Element<'a, Message>> = vec![
        text("Choose a game to open its Steam Workshop. Installed games are listed first.")
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    ];
    if installed.is_empty() && others.is_empty() {
        children.push(empty_note(
            "Your library is empty. Sign in and load your games first.",
            tokens,
        ));
        return column(children).spacing(14).width(Length::Fill).into();
    }
    if !installed.is_empty() {
        children.push(game_picker_section("Installed games", &installed, current, tokens));
    }
    if !others.is_empty() {
        children.push(game_picker_section("Other games in your library", &others, current, tokens));
    }
    column(children).spacing(14).width(Length::Fill).into()
}

fn game_picker_section<'a>(
    title: &'static str,
    games: &[&'a crate::data::model::Game],
    current: Option<AppId>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let rows: Vec<Element<'a, Message>> = games
        .iter()
        .map(|game| {
            let status = match &game.status {
                InstallStatus::Installed { .. } => "Installed",
                InstallStatus::Running | InstallStatus::Launching => "Running",
                InstallStatus::Installing { .. }
                | InstallStatus::Paused { .. }
                | InstallStatus::Updating { .. } => "Installing",
                InstallStatus::Verifying { .. } => "Checking files",
                InstallStatus::Queued => "Queued",
                InstallStatus::NotInstalled | InstallStatus::Failed { .. } => "Not installed",
            };
            let selected = current == Some(game.app_id);
            let content = row![
                text(game.name.clone()).size(14).font(medium()),
                theme::space(Length::Fill, Length::Shrink),
                text(if selected {
                    format!("{status} · Open now")
                } else {
                    status.to_string()
                })
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);
            AnimatedButton::new(content)
                .width(Length::Fill)
                .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
                .clip_radius(12.0)
                .on_press(Message::ChooseGame(game.app_id))
                .style(theme::button_style::tonal(tokens))
                .into()
        })
        .collect();
    container(
        column![
            text(title).size(16).font(medium()),
            column(rows).spacing(6).width(Length::Fill),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(18)
    .style(card_style())
    .into()
}

// -- building blocks ----------------------------------------------------------

fn card_style() -> impl Fn(&Theme) -> container::Style {
    |_t: &Theme| container::Style {
        background: Some(Background::Color(theme::SURFACE_CONTAINER)),
        text_color: Some(theme::ON_SURFACE),
        border: Border {
            color: theme::OUTLINE_VARIANT,
            width: 1.0,
            radius: 20.0.into(),
        },
        ..container::Style::default()
    }
}

fn pill_style(active: bool, tokens: Tokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        if active {
            button::Style {
                background: Some(Background::Color(if hovered {
                    theme::mix(Color::WHITE, tokens.primary(), 0.10)
                } else {
                    tokens.primary()
                })),
                text_color: tokens.on_primary(),
                border: Border {
                    radius: theme::PILL.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        } else {
            button::Style {
                background: Some(Background::Color(if hovered {
                    theme::SURFACE_HIGHEST
                } else {
                    theme::SURFACE_HIGH
                })),
                text_color: if hovered { theme::ON_SURFACE } else { theme::hex(0xD5D0D8) },
                border: Border {
                    radius: theme::PILL.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        }
    }
}

fn quiet_style(tokens: Tokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                theme::SURFACE_HIGH
            } else {
                theme::SURFACE_CONTAINER
            })),
            text_color: theme::ON_SURFACE,
            border: Border {
                color: if hovered {
                    tokens.primary()
                } else {
                    theme::OUTLINE_VARIANT
                },
                width: 1.0,
                radius: theme::PILL.into(),
            },
            ..button::Style::default()
        }
    }
}

fn badge<'a>(
    label: impl Into<String>,
    role: Role,
    icon_bytes: Option<&'static [u8]>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let (bg, fg) = badge_colors(role, tokens);
    let label = text(label.into()).size(11).font(medium()).style(text_color(fg));
    let content: Element<'a, Message> = match icon_bytes {
        Some(bytes) => row![icon(bytes, 13.0, move |_t| fg), label]
            .spacing(5)
            .align_y(Alignment::Center)
            .into(),
        None => label.into(),
    };
    container(content)
        .padding([4, 10])
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            text_color: Some(fg),
            border: Border {
                radius: theme::PILL.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn badge_colors(role: Role, _tokens: Tokens) -> (Color, Color) {
    match role {
        Role::Success => (theme::hex(0x0F3D26), theme::hex(0x9CF2B8)),
        Role::Warning => (theme::hex(0x4A3210), theme::hex(0xFFD98A)),
        Role::Danger => (theme::with_alpha(theme::ERROR, 0.22), theme::ERROR),
        Role::Accent => (theme::hex(0x4F378B), theme::hex(0xEADDFF)),
        Role::Neutral => (theme::SURFACE_HIGH, theme::ON_SURFACE_VARIANT),
    }
}

fn chip<'a>(label: impl Into<String>, role: Role, tokens: Tokens) -> Element<'a, Message> {
    let style = theme::chip_style(role, tokens);
    container(text(label.into()).size(11).font(medium()))
        .height(Length::Fixed(22.0))
        .padding([0, 8])
        .align_y(Alignment::Center)
        .style(move |t: &Theme| style(t))
        .into()
}

fn preview_slot<'a>(
    state: &'a State,
    url: &str,
    width: Length,
    height: f32,
    tokens: Tokens,
    radius: f32,
) -> Element<'a, Message> {
    if let Some(handle) = state.images.get(url).map(|path| state.art.file(path)) {
        return image(handle)
            .width(width)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into();
    }
    let failed = url.trim().is_empty() || state.images_failed.contains(url);
    let body: Element<'a, Message> = if failed {
        column![
            icon(icons::SCREENSHOT, 22.0, move |_t| theme::ON_SURFACE_VARIANT),
            text("No preview")
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into()
    } else {
        column![
            Spinner::new(18.0, tokens.primary())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Loading preview…")
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into()
    };
    container(body)
        .width(width)
        .height(Length::Fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn loading<'a>(label: &'static str, tokens: Tokens) -> Element<'a, Message> {
    container(
        row![
            Spinner::new(20.0, tokens.primary()).view(),
            text(label)
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(36.0, 0.0, 36.0, 0.0))
    .align_x(Alignment::Center)
    .into()
}

fn empty_note<'a>(message: &str, tokens: Tokens) -> Element<'a, Message> {
    let icon_color = tokens.primary();
    container(
        column![
            icon(icons::WORKSHOP, 30.0, move |_t| icon_color),
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(38.0, 20.0, 38.0, 20.0))
    .align_x(Alignment::Center)
    .style(card_style())
    .into()
}

fn error_box<'a>(message: &str, action: &'static str, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    let retry = AnimatedButton::new(text(action).size(13).font(medium()))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(on_press)
        .style(theme::button_style::tonal(tokens));
    container(
        column![
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ERROR))
                .width(Length::Fill),
            container(retry).width(Length::Fill).align_x(Alignment::End),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(16.0, 18.0, 16.0, 18.0))
    .style(card_style())
    .into()
}

fn medium() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }
}

fn text_color(color: Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_t: &Theme| iced::widget::text::Style { color: Some(color) }
}

fn fmt_count(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn game_installed(library: &library::State, app_id: AppId) -> bool {
    matches!(
        library.game(app_id).map(|game| &game.status),
        Some(InstallStatus::Installed { .. })
    )
}

pub(super) fn has_update(state: &State, item: &WorkshopItem) -> bool {
    item.manifest_id != 0
        && state
            .installed_entry(item.id)
            .map(|entry| entry.manifest_id != item.manifest_id)
            .unwrap_or(false)
}

fn format_date(unix: u32) -> String {
    if unix == 0 {
        return String::new();
    }
    let unix = unix as u64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    if now <= unix {
        return "Today".to_string();
    }
    let days = (now - unix) / 86_400;
    match days {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        days if days < 30 => format!("{days} days ago"),
        days if days < 365 => format!("{} months ago", days / 30),
        days => format!("{} years ago", days / 365),
    }
}

fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max_chars).collect();
    if let Some(pos) = cut.rfind(' ') {
        if pos > max_chars / 2 {
            cut.truncate(pos);
        }
    }
    cut.push('…');
    cut
}
