mod detail;
mod parts;

use iced::border::Radius;
use iced::widget::{
    button, column, container, image, mouse_area, progress_bar, responsive, row, stack, text, text_input,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use super::{DownloadUi, Message, Mode, PickerFilter, State};
use crate::data::model::{
    fmt_disk_bytes, AppId, Game, InstallStatus, InstalledWorkshopItem, WorkshopItem, WorkshopSort,
};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
pub(super) use parts::*;

const GAP: f32 = 24.0;

const HERO_HEIGHT: f32 = 196.0;

const CARD_RADIUS: f32 = 20.0;

const CARD_TITLE_CHARS: usize = 36;

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.game.is_none() || state.picking {
        let mut actions: Vec<Element<'a, Message>> = Vec::new();
        if state.game.is_some() {
            actions.push(
                pill(
                    "Back",
                    None,
                    false,
                    Kind::Secondary,
                    Size::Sm,
                    tokens,
                    Some(Message::CloseGamePicker),
                )
                .into(),
            );
        }
        let header = app_bar("Workshop", "Choose a game".to_string(), actions);
        let body = game_picker(library, state, tokens);
        let content: Element<'a, Message> = section(body, theme::padding4(6.0, PAD_X, 36.0, PAD_X));
        return column![header, scroll(content)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    if let Some(item_id) = state.detail {
        return detail::view(state, library, item_id, tokens);
    }
    let game_title = state
        .game
        .and_then(|id| library.game(id))
        .map(|game| game.name.clone())
        .unwrap_or_else(|| state.game_name.clone());
    let subtitle = format!("{game_title} · mods and collections from the community");

    let refresh = pill("Refresh", Some(icons::SYNC), false, Kind::Secondary, Size::Sm, tokens, Some(Message::Refresh));
    let games = pill(
        "Games",
        Some(icons::LIBRARY),
        false,
        Kind::Secondary,
        Size::Sm,
        tokens,
        Some(Message::OpenGamePicker),
    );
    let header = app_bar("Workshop", subtitle, vec![refresh.into(), games.into()]);

    let content: Element<'a, Message> = match state.mode {
        Mode::Browse => browse(state, tokens),
        Mode::Subscribed => subscribed(state, tokens),
        Mode::Installed => installed(state, tokens),
    };
    column![header, scroll(content)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn app_bar<'a>(title: &'static str, subtitle: String, actions: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let titles = column![
        text(title).size(32).font(bold()).style(fg(TEXT)),
        text(subtitle).size(14).style(fg(MUTED)),
    ]
    .spacing(2)
    .width(Length::Fill);
    let bar = row![titles, row(actions).spacing(8).align_y(Alignment::Center)]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    container(
        container(bar)
            .width(Length::Fill)
            .max_width(MAX_WIDTH)
            .padding(theme::padding4(28.0, PAD_X, 16.0, PAD_X)),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

fn toolbar<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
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
        tab("Browse".to_string(), state.mode == Mode::Browse, Message::OpenBrowse, tokens),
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
    let inner: Element<'a, Message> = if state.mode == Mode::Browse {
        row![
            tabs,
            theme::space(Length::Fill, Length::Shrink),
            container(search_field(state, tokens)).width(Length::Fixed(340.0)),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
    } else {
        row![tabs, theme::space(Length::Fill, Length::Shrink)]
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into()
    };
    section(inner, theme::padding4(0.0, PAD_X, 16.0, PAD_X))
}

fn search_field<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search mods and collections", &state.search)
        .on_input(Message::SearchChanged)
        .on_submit(Message::SearchSubmit)
        .padding(theme::padding4(10.0, 40.0, 10.0, 40.0))
        .size(13)
        .width(Length::Fill)
        .style(input_style(tokens, theme::PILL));
    let icon_layer = container(icon(icons::SEARCH, 16.0, move |_t| MUTED))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, 0.0, 0.0, 15.0))
        .align_y(Alignment::Center)
        .align_x(Alignment::Start);
    let mut layers: Vec<Element<'a, Message>> = vec![input.into(), icon_layer.into()];
    if !state.search.is_empty() {
        let clear = AnimatedButton::new(icon(icons::CLOSE, 14.0, move |_t| MUTED))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(|_t: &Theme, _s: button::Status| button::Style {
                background: None,
                text_color: MUTED,
                border: Border {
                    radius: Radius::from(theme::PILL),
                    ..Border::default()
                },
                ..button::Style::default()
            });
        layers.push(
            container(container(clear).padding(theme::padding4(0.0, 8.0, 0.0, 0.0)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::Center)
                .into(),
        );
    }
    stack(layers).width(Length::Fill).into()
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

fn count_text<'a>(total: u32, loading: bool) -> Element<'a, Message> {
    text(count_label(total, loading)).size(13).style(fg(MUTED)).into()
}

fn sort_row<'a>(state: &'a State, total: u32, tokens: Tokens) -> Element<'a, Message> {
    let mut chips: Vec<Element<'a, Message>> = Vec::new();
    for (sort, label) in [
        (WorkshopSort::Trend, "Popular"),
        (WorkshopSort::MostSubscribed, "Most subscribed"),
        (WorkshopSort::Recent, "Newest"),
        (WorkshopSort::Collections, "Collections"),
    ] {
        chips.push(sort_chip(label, state.sort == sort, Message::SortChosen(sort), tokens));
    }
    row![
        row(chips).spacing(8).align_y(Alignment::Center),
        theme::space(Length::Fill, Length::Shrink),
        count_text(total, state.list_loading),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn browse<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let searching = state.submitted_query.is_some();
    let shown = state.items.len();
    let total = state.total.max(shown as u32);
    let mut children: Vec<Element<'a, Message>> = vec![toolbar(state, tokens)];

    if searching {
        let query = state.submitted_query.clone().unwrap_or_default();
        let clear = pill("Clear search", None, false, Kind::Ghost, Size::Sm, tokens, Some(Message::SearchClear));
        let inner = row![
            text(format!("Results for “{query}”")).size(15).font(semibold()).style(fg(TEXT)),
            clear,
            theme::space(Length::Fill, Length::Shrink),
            count_text(total, state.list_loading),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        children.push(section(inner.into(), theme::padding4(0.0, PAD_X, 16.0, PAD_X)));
    } else {
        children.push(section(sort_row(state, total, tokens), theme::padding4(0.0, PAD_X, 16.0, PAD_X)));
        if let Some(collection) = state.items.iter().find(|item| item.is_collection()) {
            children.push(section(hero(state, collection, tokens), theme::padding4(0.0, PAD_X, 20.0, PAD_X)));
        }
    }

    if state.list_loading && state.items.is_empty() {
        children.push(section(
            loading("Loading the Workshop…", tokens),
            theme::padding4(8.0, PAD_X, 36.0, PAD_X),
        ));
    } else if let Some(error) = &state.list_error {
        children.push(section(
            error_box(error, "Try again", Message::RetryList, tokens),
            theme::padding4(8.0, PAD_X, 36.0, PAD_X),
        ));
    } else if state.items.is_empty() {
        let note = if searching {
            "No Workshop items match your search. Try another word."
        } else {
            "This game has no Workshop items to show."
        };
        children.push(section(empty_note(note, tokens), theme::padding4(8.0, PAD_X, 36.0, PAD_X)));
    } else {
        let featured_id = if searching {
            None
        } else {
            state.items.iter().find(|item| item.is_collection()).map(|item| item.id)
        };
        let grid_items: Vec<&WorkshopItem> = state.items.iter().filter(|item| Some(item.id) != featured_id).collect();
        if !grid_items.is_empty() {
            children.push(section(
                cards_grid(state, grid_items, tokens),
                theme::padding4(0.0, PAD_X, 24.0, PAD_X),
            ));
        }
        if shown < total as usize {
            children.push(section(
                load_more(state, shown, total, tokens),
                theme::padding4(0.0, PAD_X, 36.0, PAD_X),
            ));
        }
    }
    column(children).width(Length::Fill).into()
}

fn hero<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut layers: Vec<Element<'a, Message>> = vec![preview_slot(
        state,
        &item.preview_url,
        Length::Fill,
        HERO_HEIGHT,
        24.0,
        tokens,
    )];
    layers.push(
        container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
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
    let label = container(text("FEATURED COLLECTION").size(11).font(semibold()).style(fg(Color::WHITE)))
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(Color { a: 0.6, ..Color::BLACK })),
            border: Border {
                radius: Radius::from(theme::PILL),
                ..Border::default()
            },
            ..container::Style::default()
        });
    let meta = format!("{} mods · {} subscribers", item.children.len(), fmt_short(item.subscriptions));
    let view_button = pill(
        "View collection",
        Some(icons::ARROW_RIGHT),
        true,
        Kind::Primary,
        Size::Sm,
        tokens,
        Some(Message::OpenItem(item.id)),
    );
    let content = container(
        column![
            label,
            text(shorten(&item.title, 48))
                .size(32)
                .font(bold())
                .style(fg(Color::WHITE))
                .width(Length::Fill)
                .wrapping(iced::widget::text::Wrapping::None),
            text(meta).size(14).style(fg(theme::hex(0xE6E1E5))),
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
    stack(layers).width(Length::Fill).height(Length::Fixed(HERO_HEIGHT)).into()
}

fn hero_scrim() -> Background {
    use iced::gradient::Linear;
    use iced::Radians;
    Background::Gradient(iced::Gradient::Linear(
        Linear::new(Radians(std::f32::consts::FRAC_PI_2))
            .add_stop(0.0, Color { a: 0.90, ..Color::BLACK })
            .add_stop(0.55, Color { a: 0.55, ..Color::BLACK })
            .add_stop(1.0, Color { a: 0.25, ..Color::BLACK }),
    ))
}

fn subscribed<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = vec![toolbar(state, tokens)];
    if let Some(error) = &state.subscribed_error {
        children.push(section(
            error_box(error, "Try again", Message::RetrySubscribed, tokens),
            theme::padding4(0.0, PAD_X, 36.0, PAD_X),
        ));
    } else if state.subscribed_loading && !state.subscribed_loaded {
        children.push(section(
            loading("Loading your subscriptions…", tokens),
            theme::padding4(8.0, PAD_X, 36.0, PAD_X),
        ));
    } else {
        let items: Vec<&WorkshopItem> = state
            .subscribed_order
            .iter()
            .filter_map(|id| state.known.get(id))
            .collect();
        if items.is_empty() {
            children.push(section(
                empty_note(
                    "You are not subscribed to any Workshop items for this game. Press Subscribe on an item to add it here.",
                    tokens,
                ),
                theme::padding4(0.0, PAD_X, 36.0, PAD_X),
            ));
        } else {
            children.push(section(
                cards_grid(state, items, tokens),
                theme::padding4(0.0, PAD_X, 24.0, PAD_X),
            ));
        }
    }
    column(children).width(Length::Fill).into()
}

fn installed<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = vec![toolbar(state, tokens)];
    if let Some(error) = &state.installed_error {
        children.push(section(
            error_box(error, "Try again", Message::OpenInstalled, tokens),
            theme::padding4(0.0, PAD_X, 36.0, PAD_X),
        ));
    }
    if !state.installed_loaded {
        children.push(section(
            loading("Reading the installed items…", tokens),
            theme::padding4(8.0, PAD_X, 36.0, PAD_X),
        ));
    } else if state.installed.is_empty() {
        children.push(section(
            empty_note(
                "No Workshop items are installed for this game yet. Open an item and press Download to install it.",
                tokens,
            ),
            theme::padding4(0.0, PAD_X, 36.0, PAD_X),
        ));
    } else {
        children.push(section(
            installed_grid(state, tokens),
            theme::padding4(0.0, PAD_X, 24.0, PAD_X),
        ));
    }
    column(children).width(Length::Fill).into()
}

fn columns_for(width: f32) -> usize {
    if width >= 920.0 {
        3
    } else if width >= 600.0 {
        2
    } else {
        1
    }
}

fn card_image_height(width: f32, cols: usize) -> f32 {
    let cols = cols.max(1) as f32;
    let cell = ((width - GAP * (cols - 1.0)) / cols).max(120.0);
    (cell / 1.7778).round()
}

fn cards_grid<'a>(state: &'a State, items: Vec<&'a WorkshopItem>, tokens: Tokens) -> Element<'a, Message> {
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

fn card_meta<'a>(item: &WorkshopItem) -> Option<Element<'a, Message>> {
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
    if meta.is_empty() {
        return None;
    }
    Some(
        row![
            icon(icons::CLOCK, 13.0, move |_t| MUTED),
            text(meta.join(" · "))
                .size(12)
                .style(fg(MUTED))
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
    )
}

fn card_tags<'a>(item: &WorkshopItem) -> Option<Element<'a, Message>> {
    let mut tags: Vec<Element<'a, Message>> = Vec::new();
    if item.is_collection() {
        tags.push(tag("Collection", 6.0, 3.0, 8.0));
    }
    for name in item.tags.iter().take(3) {
        tags.push(tag(name.clone(), 6.0, 3.0, 8.0));
    }
    if tags.is_empty() {
        return None;
    }
    Some(
        container(FlowRow::new(tags, 6.0).line_spacing(6.0).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fixed(22.0))
            .clip(true)
            .into(),
    )
}

fn card_footer<'a>(subscribers: String, action: Element<'a, Message>) -> Element<'a, Message> {
    row![
        row![
            icon(icons::USERS, 14.0, move |_t| MUTED),
            text(subscribers)
                .size(13)
                .style(fg(MUTED))
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        theme::space(Length::Fill, Length::Shrink),
        action,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn item_card<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens, image_height: f32) -> Element<'a, Message> {
    let installed = state.installed_entry(item.id).is_some();
    let subscribed = state.subscribed_ids.contains(&item.id);
    let update = has_update(state, item);
    let download = state.current_download().filter(|download| download.item_id == item.id);

    let top_radius = Radius {
        top_left: CARD_RADIUS,
        top_right: CARD_RADIUS,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    let mut layers: Vec<Element<'a, Message>> = vec![preview_slot(
        state,
        &item.preview_url,
        Length::Fill,
        image_height,
        top_radius,
        tokens,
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
        container(
            text(shorten(&item.title, CARD_TITLE_CHARS))
                .size(17)
                .font(semibold())
                .style(fg(TEXT))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true),
    )
    .on_press(Message::OpenItem(item.id));

    let mut body: Vec<Element<'a, Message>> = vec![title.into()];
    if let Some(meta) = card_meta(item) {
        body.push(meta);
    }
    if let Some(tags) = card_tags(item) {
        body.push(tags);
    }
    if let Some(download) = download {
        body.push(download_progress(download, tokens));
    }
    body.push(card_footer(
        format!("{} subscribers", fmt_short(item.subscriptions)),
        card_action(state, item, download, subscribed, tokens),
    ));

    let info = container(column(body).spacing(10).width(Length::Fill))
        .width(Length::Fill)
        .padding(16);
    container(column![open_image, info].spacing(0).width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(panel(CARD_RADIUS))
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
        let label = if download.preparing {
            "Preparing…".to_string()
        } else if download.bytes_total == 0 {
            "Downloading…".to_string()
        } else {
            let percent = (download.fraction() * 100.0).floor() as u32;
            if download.paused {
                format!("Paused · {percent}%")
            } else {
                format!("Downloading · {percent}%")
            }
        };
        return Some(badge(label, Tone::Accent, Some(icons::DOWNLOADS), tokens));
    }
    if update {
        return Some(badge("Update available", Tone::Warning, Some(icons::DOWNLOADS), tokens));
    }
    if installed {
        return Some(badge("Installed", Tone::Success, Some(icons::CHECK), tokens));
    }
    if subscribed {
        return Some(badge("Subscribed", Tone::Accent, Some(icons::CHECK), tokens));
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
            return pill("Resume", Some(icons::PLAY), false, Kind::Primary, Size::Sm, tokens, Some(Message::ResumeDownload)).into();
        }
        if download.preparing {
            return pill("Cancel", None, false, Kind::Secondary, Size::Sm, tokens, Some(Message::CancelDownload)).into();
        }
        return pill("Pause", Some(icons::PAUSE), false, Kind::Secondary, Size::Sm, tokens, Some(Message::PauseDownload)).into();
    }
    let busy = state.subscription_busy == Some(item.id);
    if state.installed_entry(item.id).is_some() && !subscribed {
        return pill(
            "Installed",
            Some(icons::CHECK),
            false,
            Kind::Secondary,
            Size::Sm,
            tokens,
            Some(Message::OpenItem(item.id)),
        )
        .into();
    }
    if subscribed {
        return pill(
            "Subscribed",
            Some(icons::CHECK),
            false,
            Kind::Secondary,
            Size::Sm,
            tokens,
            if busy { None } else { Some(Message::Unsubscribe(item.id)) },
        )
        .into();
    }
    pill(
        if busy { "…" } else { "Subscribe" },
        Some(icons::PLUS),
        false,
        Kind::Primary,
        Size::Sm,
        tokens,
        if busy { None } else { Some(Message::Subscribe(item.id)) },
    )
    .into()
}

pub(super) fn download_progress<'a>(download: &DownloadUi, tokens: Tokens) -> Element<'a, Message> {
    let percent = (download.fraction() * 100.0).floor() as u32;
    let line = if download.paused {
        format!(
            "Paused · {percent}% · {} of {}",
            fmt_disk_bytes(download.bytes_done),
            fmt_disk_bytes(download.bytes_total)
        )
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
            .style(progress_style(tokens)),
        text(line).size(12).style(fg(MUTED)),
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
    let subscribers = known
        .map(|item| format!("{} subscribers", fmt_short(item.subscriptions)))
        .unwrap_or_else(|| format!("Item {}", entry.item_id));

    let top_radius = Radius {
        top_left: CARD_RADIUS,
        top_right: CARD_RADIUS,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    let mut layers: Vec<Element<'a, Message>> = vec![preview_slot(
        state,
        &preview_url,
        Length::Fill,
        image_height,
        top_radius,
        tokens,
    )];
    let badge_el = if update {
        badge("Update available", Tone::Warning, Some(icons::DOWNLOADS), tokens)
    } else {
        badge("Installed", Tone::Success, Some(icons::CHECK), tokens)
    };
    layers.push(
        container(badge_el)
            .width(Length::Fill)
            .height(Length::Fixed(image_height))
            .padding(12)
            .align_x(Alignment::Start)
            .align_y(Alignment::Start)
            .into(),
    );
    let image_stack = stack(layers)
        .width(Length::Fill)
        .height(Length::Fixed(image_height));
    let open_image = mouse_area(image_stack).on_press(Message::OpenItem(entry.item_id));
    let title_el = mouse_area(
        container(
            text(shorten(&title, CARD_TITLE_CHARS))
                .size(17)
                .font(semibold())
                .style(fg(TEXT))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true),
    )
    .on_press(Message::OpenItem(entry.item_id));

    let mut meta: Vec<String> = vec![format!("{} on disk", fmt_disk_bytes(entry.size))];
    let updated = known
        .map(|item| format_date(item.time_updated))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| format_date(entry.time_updated));
    if !updated.is_empty() {
        meta.push(format!("Updated {updated}"));
    }
    let meta_el = row![
        icon(icons::CLOCK, 13.0, move |_t| MUTED),
        text(meta.join(" · "))
            .size(12)
            .style(fg(MUTED))
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let removing = state.removing == Some(entry.item_id);
    let busy = removing || state.removing.is_some();
    let action: Element<'a, Message> = pill(
        if removing { "Removing…" } else { "Remove" },
        if removing { None } else { Some(icons::TRASH) },
        false,
        Kind::Secondary,
        Size::Sm,
        tokens,
        if busy { None } else { Some(Message::Remove(entry.item_id)) },
    )
    .into();

    let mut body: Vec<Element<'a, Message>> = vec![title_el.into(), meta_el.into()];
    if let Some(item) = known {
        if let Some(tags) = card_tags(item) {
            body.push(tags);
        }
    }
    body.push(card_footer(subscribers, action));

    let info = container(column(body).spacing(10).width(Length::Fill))
        .width(Length::Fill)
        .padding(16);
    container(column![open_image, info].spacing(0).width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(panel(CARD_RADIUS))
        .into()
}

fn load_more<'a>(state: &'a State, shown: usize, total: u32, tokens: Tokens) -> Element<'a, Message> {
    let label = if state.list_loading_more { "Loading more…" } else { "Load more" };
    let more = pill(
        label,
        None,
        false,
        Kind::Secondary,
        Size::Md,
        tokens,
        if state.list_loading_more { None } else { Some(Message::LoadMore) },
    );
    container(
        row![
            text(format!("Showing {shown} of {total} items")).size(13).style(fg(MUTED)),
            more,
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

fn game_picker<'a>(library: &'a library::State, state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let (installed, others) = state.picker_groups(library);
    let (installed_total, other_total) = state.picker_counts(library);
    let total_games = installed_total + other_total;
    let intro = text("Choose a game to open its Steam Workshop.").size(14).style(fg(MUTED));
    if total_games == 0 {
        return column![
            intro,
            empty_note("Your library is empty. Sign in and load your games first.", tokens)
        ]
        .spacing(16)
        .width(Length::Fill)
        .into();
    }
    let filter = state.picker_filter();
    let count_for = |option: PickerFilter| match option {
        PickerFilter::All => total_games,
        PickerFilter::Installed => installed_total,
        PickerFilter::Other => other_total,
    };
    let mut chips: Vec<Element<'a, Message>> = Vec::new();
    for option in PickerFilter::ALL {
        chips.push(sort_chip(
            format!("{} · {}", option.label(), count_for(option)),
            filter == option,
            Message::PickerFilter(option),
            tokens,
        ));
    }
    let shown = installed.len() + others.len();
    let count_label = if shown == 1 { "1 game".to_string() } else { format!("{shown} games") };
    let toolbar: Element<'a, Message> = FlowRow::new(
        vec![
            container(picker_search_field(state, tokens))
                .width(Length::Fixed(280.0))
                .into(),
            row(chips).spacing(8).align_y(Alignment::Center).into(),
            text(count_label).size(13).style(fg(MUTED)).into(),
        ],
        12.0,
    )
    .line_spacing(10.0)
    .width(Length::Fill)
    .into();

    let mut children: Vec<Element<'a, Message>> = vec![intro.into(), toolbar];
    if installed.is_empty() && others.is_empty() {
        children.push(empty_note("No games match your search or filter.", tokens));
        return column(children).spacing(16).width(Length::Fill).into();
    }
    if !installed.is_empty() {
        children.push(picker_section(
            "Installed games",
            installed,
            state.game,
            library,
            tokens,
        ));
    }
    if !others.is_empty() {
        children.push(picker_section(
            "Other games in your library",
            others,
            state.game,
            library,
            tokens,
        ));
    }
    column(children).spacing(18).width(Length::Fill).into()
}

fn picker_search_field<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search your library", state.picker_search())
        .on_input(Message::PickerSearchChanged)
        .padding(theme::padding4(9.0, 38.0, 9.0, 38.0))
        .size(13)
        .width(Length::Fill)
        .style(input_style(tokens, theme::PILL));
    let icon_layer = container(icon(icons::SEARCH, 16.0, move |_t| MUTED))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, 0.0, 0.0, 14.0))
        .align_y(Alignment::Center)
        .align_x(Alignment::Start);
    let mut layers: Vec<Element<'a, Message>> = vec![input.into(), icon_layer.into()];
    if !state.picker_search().is_empty() {
        let clear = AnimatedButton::new(icon(icons::CLOSE, 14.0, move |_t| MUTED))
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::PickerSearchClear)
            .style(|_t: &Theme, _s: button::Status| button::Style {
                background: None,
                text_color: MUTED,
                border: Border {
                    radius: Radius::from(theme::PILL),
                    ..Border::default()
                },
                ..button::Style::default()
            });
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

fn picker_section<'a>(
    title: &'static str,
    games: Vec<&'a Game>,
    current: Option<AppId>,
    library: &'a library::State,
    tokens: Tokens,
) -> Element<'a, Message> {
    let heading = row![
        text(title).size(16).font(semibold()).style(fg(TEXT)),
        count_chip(games.len().to_string()),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let grid = picker_grid(games, current, library, tokens);
    column![heading, grid].spacing(10).width(Length::Fill).into()
}

fn picker_grid<'a>(
    games: Vec<&'a Game>,
    current: Option<AppId>,
    library: &'a library::State,
    tokens: Tokens,
) -> Element<'a, Message> {
    responsive(move |size| {
        let width = size.width;
        let columns: usize = if width >= 1180.0 {
            4
        } else if width >= 860.0 {
            3
        } else if width >= 560.0 {
            2
        } else {
            1
        };
        let gap = 18.0;
        let cell_w = ((width - gap * (columns as f32 - 1.0)) / columns as f32).max(180.0);
        let art_h = (cell_w / 1.75).round().clamp(140.0, 240.0);
        let mut rows: Vec<Element<'a, Message>> = Vec::new();
        for chunk in games.chunks(columns) {
            let mut cells: Vec<Element<'a, Message>> = Vec::new();
            for game in chunk {
                cells.push(picker_game_card(game, current, library, art_h, tokens));
            }
            for _ in chunk.len()..columns {
                cells.push(theme::space(Length::Fill, Length::Shrink).into());
            }
            rows.push(row(cells).spacing(gap).width(Length::Fill).into());
        }
        column(rows).spacing(gap).width(Length::Fill).into()
    })
    .width(Length::Fill)
    .into()
}

fn game_meta(game: &Game) -> String {
    let mut parts: Vec<String> = Vec::new();
    for value in [game.playtime.as_str(), game.genre.as_str(), game.developer.as_str()] {
        let value = value.trim();
        if !value.is_empty() && value != "—" && value != "-" {
            parts.push(value.to_string());
        }
    }
    if parts.is_empty() {
        game.size_label.clone()
    } else {
        parts.join(" · ")
    }
}

fn picker_game_card<'a>(
    game: &'a Game,
    current: Option<AppId>,
    library: &'a library::State,
    art_h: f32,
    tokens: Tokens,
) -> Element<'a, Message> {
    let art_radius = Radius {
        top_left: 20.0,
        top_right: 20.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    let opening = current == Some(game.app_id);
    let badge_el: Element<'a, Message> = if opening {
        badge("Open now", Tone::Accent, Some(icons::CHECK), tokens)
    } else {
        match &game.status {
            InstallStatus::Installed { .. } => badge("Installed", Tone::Success, Some(icons::CHECK), tokens),
            InstallStatus::Running | InstallStatus::Launching => badge("Running", Tone::Accent, None, tokens),
            InstallStatus::Installing { .. }
            | InstallStatus::Paused { .. }
            | InstallStatus::Updating { .. } => badge("Installing", Tone::Warning, None, tokens),
            InstallStatus::Verifying { .. } | InstallStatus::Queued => {
                badge("Queued", Tone::Neutral, None, tokens)
            }
            InstallStatus::NotInstalled | InstallStatus::Failed { .. } => {
                badge("Not installed", Tone::Neutral, None, tokens)
            }
        }
    };
    let art: Element<'a, Message> = match library.art().hero(game).or_else(|| library.art().cover(game)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(art_h))
            .content_fit(ContentFit::Cover)
            .border_radius(art_radius)
            .into(),
        None => {
            let initial = game
                .name
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().collect::<String>())
                .unwrap_or_default();
            container(text(initial).size(34).font(bold()).style(fg(MUTED)))
                .width(Length::Fill)
                .height(Length::Fixed(art_h))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_t: &Theme| container::Style {
                    background: Some(Background::Color(CARD_HIGH)),
                    border: Border {
                        radius: art_radius,
                        ..Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
        }
    };
    let art_stack: Element<'a, Message> = stack(vec![
        art,
        container(badge_el)
            .width(Length::Fill)
            .height(Length::Fixed(art_h))
            .align_x(Alignment::Start)
            .align_y(Alignment::Start)
            .padding(10)
            .into(),
    ])
    .width(Length::Fill)
    .into();
    let info = container(
        column![
            text(shorten(&game.name, 42))
                .size(15)
                .font(semibold())
                .style(fg(TEXT))
                .wrapping(iced::widget::text::Wrapping::None),
            text(game_meta(game))
                .size(12)
                .style(fg(MUTED))
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(4)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 14.0, 14.0, 14.0));
    let content = column![art_stack, info].spacing(0).width(Length::Fill);
    AnimatedButton::new(content)
        .width(Length::Fill)
        .padding(0)
        .clip_radius(20.0)
        .on_press(Message::ChooseGame(game.app_id))
        .style(move |_t: &Theme, status: button::Status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(CARD)),
                text_color: TEXT,
                border: Border {
                    color: if hovered { tokens.primary() } else { OUTLINE },
                    width: 1.0,
                    radius: Radius::from(20.0),
                },
                ..button::Style::default()
            }
        })
        .into()
}
