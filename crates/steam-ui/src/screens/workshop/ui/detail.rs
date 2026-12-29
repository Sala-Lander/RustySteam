use iced::widget::{button, column, container, mouse_area, responsive, row, text, text_input};
use iced::{Alignment, Border, Element, Length, Theme};

use super::parts::*;
use super::download_progress;
use crate::data::model::{fmt_disk_bytes, AppId, WorkshopComment, WorkshopItem};
use crate::icons::{self, icon};
use crate::screens::library::State as LibraryState;
use crate::screens::workshop::{Message, State, MAX_DESCRIPTION_CHARS, MAX_DETAIL_PREVIEWS};
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

const SIDE_WIDTH: f32 = 360.0;

const GAP: f32 = 24.0;

pub fn view<'a>(state: &'a State, library: &'a LibraryState, item_id: u64, tokens: Tokens) -> Element<'a, Message> {
    let game_title = state
        .game
        .and_then(|id| library.game(id))
        .map(|game| game.name.clone())
        .unwrap_or_else(|| state.game_name.clone());
    let known = state.known.get(&item_id);

    let back = pill(
        "Back to Workshop",
        Some(icons::BACK),
        false,
        Kind::Secondary,
        Size::Sm,
        tokens,
        Some(Message::Back),
    );
    let crumbs = match known {
        Some(item) => format!("Workshop / {game_title} / {}", item.title),
        None => format!("Workshop / {game_title} / Item {item_id}"),
    };
    let mut top: Vec<Element<'a, Message>> = vec![
        back.into(),
        text(shorten(&crumbs, 96))
            .size(14)
            .style(fg(MUTED))
            .width(Length::Fill)
            .into(),
    ];
    if let Some(item) = known {
        let open = pill(
            "Open in Steam",
            Some(icons::EXTERNAL),
            true,
            Kind::Secondary,
            Size::Sm,
            tokens,
            Some(Message::OpenUrl(item.page_url())),
        );
        top.push(open.into());
    }
    let topbar = row(top).spacing(12).align_y(Alignment::Center).width(Length::Fill);
    let mut page: Vec<Element<'a, Message>> = vec![section(topbar.into(), theme::padding4(20.0, PAD_X, 12.0, PAD_X))];
    match known {
        Some(item) => page.extend(item_page(state, library, item, tokens)),
        None => page.push(section(
            fallback(state, item_id, tokens),
            theme::padding4(0.0, PAD_X, 36.0, PAD_X),
        )),
    }
    scroll(column(page).width(Length::Fill).into())
}

fn item_page<'a>(
    state: &'a State,
    library: &'a LibraryState,
    item: &'a WorkshopItem,
    tokens: Tokens,
) -> Vec<Element<'a, Message>> {
    let mut out: Vec<Element<'a, Message>> = Vec::new();
    out.push(section(title_block(state, item, tokens), theme::padding4(0.0, PAD_X, 20.0, PAD_X)));
    out.push(section(main_row(state, library, item, tokens), theme::padding4(0.0, PAD_X, 24.0, PAD_X)));
    if let Some(more) = more_like(state, item, tokens) {
        out.push(more);
    }
    out.push(section(comments(state, item, tokens), theme::padding4(0.0, PAD_X, 36.0, PAD_X)));
    out
}

fn title_block<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let installed = state.installed_entry(item.id).is_some();
    let subscribed = state.subscribed_ids.contains(&item.id);
    let update = has_update(state, item);

    let mut chips: Vec<Element<'a, Message>> = Vec::new();
    if item.is_collection() {
        chips.push(tag("Collection", 8.0, 4.0, 10.0));
    }
    for name in item.tags.iter().take(3) {
        chips.push(tag(name.clone(), 8.0, 4.0, 10.0));
    }
    if installed {
        chips.push(badge("Installed", Tone::Success, Some(icons::CHECK), tokens));
    }
    if update {
        chips.push(badge("Update available", Tone::Warning, Some(icons::DOWNLOADS), tokens));
    }
    if subscribed && !installed {
        chips.push(badge("Subscribed", Tone::Accent, Some(icons::CHECK), tokens));
    }

    let mut facts: Vec<String> = Vec::new();
    let updated = format_date(item.time_updated);
    if !updated.is_empty() {
        facts.push(format!("Updated {updated}"));
    }
    if item.file_size > 0 {
        facts.push(fmt_disk_bytes(item.file_size));
    }
    facts.push(format!("{} subscribers", fmt_count(item.subscriptions)));

    let meta = FlowRow::new(
        vec![
            text(facts.join(" · ")).size(14).style(fg(MUTED)).into(),
            text("·").size(14).style(fg(MUTED)).into(),
            text(format!("Item {}", item.id))
                .size(12)
                .font(iced::Font::MONOSPACE)
                .style(fg(MUTED))
                .into(),
        ],
        10.0,
    )
    .line_spacing(6.0)
    .width(Length::Fill);

    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if !chips.is_empty() {
        children.push(FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill).into());
    }
    children.push(
        text(item.title.clone())
            .size(44)
            .font(bold())
            .style(fg(TEXT))
            .width(Length::Fill)
            .into(),
    );
    children.push(meta.into());
    column(children).spacing(10).width(Length::Fill).into()
}

fn main_row<'a>(
    state: &'a State,
    library: &'a LibraryState,
    item: &'a WorkshopItem,
    tokens: Tokens,
) -> Element<'a, Message> {
    let urls = preview_urls(item);
    let selected = state.gallery.min(urls.len().saturating_sub(1));
    let main_url = urls.get(selected).cloned().unwrap_or_default();
    let app_id = state.game.unwrap_or(AppId(item.app_id));
    responsive(move |size| {
        let left = left_column(state, item, &urls, selected, &main_url, tokens);
        let right = right_column(state, library, item, app_id, tokens);
        if size.width < 960.0 {
            column![left, right].spacing(GAP).width(Length::Fill).into()
        } else {
            row![
                container(left).width(Length::Fill),
                container(right).width(Length::Fixed(SIDE_WIDTH)),
            ]
            .spacing(GAP)
            .align_y(Alignment::Start)
            .width(Length::Fill)
            .into()
        }
    })
    .width(Length::Fill)
    .into()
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

fn left_column<'a>(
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
        preview_slot(state, &main_for_layout, Length::Fill, height, 24.0, tokens)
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
                preview_slot(state, &thumb_url, Length::Fill, height, 13.0, tokens)
            })
            .width(Length::Fill);
            let thumb = AnimatedButton::new(thumb_image)
                .width(Length::Fill)
                .padding(2)
                .clip_radius(16.0)
                .on_press(Message::GallerySelect(index))
                .style(move |_t: &Theme, _s: button::Status| button::Style {
                    background: None,
                    text_color: TEXT,
                    border: Border {
                        color: if active { tokens.primary() } else { iced::Color::TRANSPARENT },
                        width: 2.0,
                        radius: 16.0.into(),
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
    let mut about: Vec<Element<'a, Message>> = vec![text(about_title).size(20).font(bold()).style(fg(TEXT)).into()];
    if item.description.trim().is_empty() {
        about.push(text("This item has no description.").size(14).style(fg(MUTED)).into());
    } else {
        about.push(
            text(shorten(&item.description, MAX_DESCRIPTION_CHARS))
                .size(16)
                .line_height(1.45)
                .style(fg(MUTED))
                .width(Length::Fill)
                .into(),
        );
    }
    let more_tags: Vec<Element<'a, Message>> = item
        .tags
        .iter()
        .skip(3)
        .take(8)
        .map(|name| tag(name.clone(), 8.0, 4.0, 10.0))
        .collect();
    if !more_tags.is_empty() {
        about.push(FlowRow::new(more_tags, 6.0).line_spacing(6.0).width(Length::Fill).into());
    }
    left.push(
        container(column(about).spacing(12).width(Length::Fill))
            .width(Length::Fill)
            .padding(24)
            .style(panel(24.0))
            .into(),
    );

    if item.is_collection() && !item.children.is_empty() {
        left.push(collection_items(state, item, tokens));
    }

    column(left).spacing(16).width(Length::Fill).into()
}

fn collection_items<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let ids: Vec<u64> = item.children.clone();
    let heading = row![
        text("Items in this collection").size(20).font(bold()).style(fg(TEXT)),
        count_chip(format!("{}", ids.len())),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let grid = responsive(move |size| {
        let cols = if size.width >= 600.0 {
            3
        } else if size.width >= 380.0 {
            2
        } else {
            1
        };
        let mut rows_out: Vec<Element<'a, Message>> = Vec::new();
        for chunk in ids.chunks(cols) {
            let mut cells: Vec<Element<'a, Message>> = chunk
                .iter()
                .map(|id| container(child_card(state, *id, tokens)).width(Length::Fill).into())
                .collect();
            while cells.len() < cols {
                cells.push(theme::space(Length::Fill, Length::Shrink).into());
            }
            rows_out.push(
                row(cells)
                    .spacing(16)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
            );
        }
        column(rows_out).spacing(16).width(Length::Fill).into()
    })
    .width(Length::Fill);
    column![heading, grid].spacing(12).width(Length::Fill).into()
}

fn child_card<'a>(state: &'a State, id: u64, tokens: Tokens) -> Element<'a, Message> {
    match state.known.get(&id) {
        Some(child) => mini_card(state, child, tokens),
        None => {
            let url = String::new();
            let picture = responsive(move |size| {
                let height = (size.width / 1.7778).max(80.0);
                preview_slot(state, &url, Length::Fill, height, 16.0, tokens)
            })
            .width(Length::Fill);
            let body = column![
                picture,
                text(format!("Workshop item {id}")).size(15).font(semibold()).style(fg(TEXT)),
                text("Details not loaded yet").size(12).style(fg(MUTED)),
            ]
            .spacing(8)
            .width(Length::Fill);
            mouse_area(body).on_press(Message::OpenItem(id)).into()
        }
    }
}

fn right_column<'a>(
    state: &'a State,
    library: &'a LibraryState,
    item: &'a WorkshopItem,
    app_id: AppId,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut side: Vec<Element<'a, Message>> = vec![action_panel(state, library, item, app_id, tokens)];
    if let Some(parent) = collection_parent(state, item.id) {
        side.push(collection_card(parent, tokens));
    }
    column(side).spacing(16).width(Length::Fill).into()
}

fn collection_parent(state: &State, item_id: u64) -> Option<&WorkshopItem> {
    state
        .known
        .values()
        .find(|known| known.id != item_id && known.is_collection() && known.children.contains(&item_id))
}

fn collection_card<'a>(parent: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let meta = format!(
        "{} mods · {} subscribers",
        parent.children.len(),
        fmt_short(parent.subscriptions)
    );
    let view_button = pill(
        "View collection",
        Some(icons::ARROW_RIGHT),
        true,
        Kind::Secondary,
        Size::Sm,
        tokens,
        Some(Message::OpenItem(parent.id)),
    )
    .width(Length::Fill);
    container(
        column![
            text("PART OF A COLLECTION").size(11).font(semibold()).style(fg(MUTED)),
            text(shorten(&parent.title, 34))
                .size(17)
                .font(semibold())
                .style(fg(TEXT))
                .wrapping(iced::widget::text::Wrapping::None),
            text(meta).size(14).style(fg(MUTED)),
            container(view_button).padding(theme::padding4(8.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(6)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(20)
    .style(panel(24.0))
    .into()
}

fn action_panel<'a>(
    state: &'a State,
    library: &'a LibraryState,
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

    let (status_label, status_tone, status_icon): (String, Tone, Option<&'static [u8]>) = if let Some(download) = download
    {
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
        (label, Tone::Accent, Some(icons::DOWNLOADS))
    } else if update && installed_entry.is_some() {
        ("Update available".to_string(), Tone::Warning, Some(icons::DOWNLOADS))
    } else if installed_entry.is_some() {
        ("Installed".to_string(), Tone::Success, Some(icons::CHECK))
    } else if subscribed {
        ("Subscribed".to_string(), Tone::Accent, Some(icons::CHECK))
    } else {
        ("Not installed".to_string(), Tone::Neutral, None)
    };
    children.push(
        row![
            text("Your copy").size(14).style(fg(MUTED)),
            theme::space(Length::Fill, Length::Shrink),
            badge(status_label, status_tone, status_icon, tokens),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );

    if let Some(download) = download {
        children.push(download_progress(download, tokens));
    }

    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    let mut primary_used = false;

    if let Some(download) = download {
        if download.paused {
            buttons.push(
                pill(
                    "Resume download",
                    Some(icons::PLAY),
                    false,
                    Kind::Primary,
                    Size::Lg,
                    tokens,
                    Some(Message::ResumeDownload),
                )
                .width(Length::Fill)
                .into(),
            );
            primary_used = true;
        } else if !download.preparing {
            buttons.push(
                pill(
                    "Pause download",
                    Some(icons::PAUSE),
                    false,
                    Kind::Secondary,
                    Size::Lg,
                    tokens,
                    Some(Message::PauseDownload),
                )
                .width(Length::Fill)
                .into(),
            );
        }
        buttons.push(
            pill(
                "Cancel download",
                None,
                false,
                Kind::Secondary,
                Size::Lg,
                tokens,
                Some(Message::CancelDownload),
            )
            .width(Length::Fill)
            .into(),
        );
    } else if game_installed && downloadable {
        let label = match installed_entry {
            Some(entry) if item.manifest_id != 0 && entry.manifest_id != item.manifest_id => "Update now",
            Some(_) => "Reinstall",
            None => "Download",
        };
        let disabled = state.any_download().is_some();
        buttons.push(
            pill(
                label,
                Some(icons::DOWNLOADS),
                false,
                Kind::Primary,
                Size::Lg,
                tokens,
                if disabled { None } else { Some(Message::Download(item.id)) },
            )
            .width(Length::Fill)
            .into(),
        );
        primary_used = true;
    }

    if collection {
        let busy = state.collection_busy;
        let kind = if primary_used { Kind::Secondary } else { Kind::Primary };
        primary_used = true;
        let label = if busy {
            "Subscribing…".to_string()
        } else {
            format!("Subscribe to all ({})", item.children.len())
        };
        buttons.push(
            pill(
                label,
                if busy { None } else { Some(icons::PLUS) },
                false,
                kind,
                Size::Lg,
                tokens,
                if busy { None } else { Some(Message::SubscribeCollection(item.id)) },
            )
            .width(Length::Fill)
            .into(),
        );
    }

    let busy_sub = state.subscription_busy == Some(item.id);
    let kind = if primary_used { Kind::Secondary } else { Kind::Primary };
    if subscribed {
        buttons.push(
            pill(
                if busy_sub { "Working…" } else { "Unsubscribe" },
                if busy_sub { None } else { Some(icons::CLOSE) },
                false,
                kind,
                Size::Lg,
                tokens,
                if busy_sub { None } else { Some(Message::Unsubscribe(item.id)) },
            )
            .width(Length::Fill)
            .into(),
        );
    } else {
        buttons.push(
            pill(
                if busy_sub { "Working…" } else { "Subscribe" },
                if busy_sub { None } else { Some(icons::PLUS) },
                false,
                kind,
                Size::Lg,
                tokens,
                if busy_sub { None } else { Some(Message::Subscribe(item.id)) },
            )
            .width(Length::Fill)
            .into(),
        );
    }

    if installed_entry.is_some() && download.is_none() {
        let removing = state.removing == Some(item.id);
        let disabled = removing || state.removing.is_some();
        buttons.push(
            pill(
                if removing { "Removing…" } else { "Remove from disk" },
                if disabled { None } else { Some(icons::TRASH) },
                false,
                Kind::Danger,
                Size::Lg,
                tokens,
                if disabled { None } else { Some(Message::Remove(item.id)) },
            )
            .width(Length::Fill)
            .into(),
        );
    }

    if !buttons.is_empty() {
        children.push(column(buttons).spacing(8).width(Length::Fill).into());
    }

    if let Some((_, error)) = state.download_error.as_ref().filter(|(id, _)| *id == item.id) {
        children.push(
            container(text(error.clone()).size(12).style(fg(ERROR)).width(Length::Fill))
                .width(Length::Fill)
                .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                .style(|_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(theme::with_alpha(ERROR, 0.12))),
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
            Some(crate::data::model::InstallStatus::Running)
            | Some(crate::data::model::InstallStatus::Launching) => {
                "Stop the game first. Workshop items are downloaded while the game is not running.".to_string()
            }
            Some(crate::data::model::InstallStatus::Installing { .. })
            | Some(crate::data::model::InstallStatus::Paused { .. })
            | Some(crate::data::model::InstallStatus::Updating { .. })
            | Some(crate::data::model::InstallStatus::Verifying { .. })
            | Some(crate::data::model::InstallStatus::Queued) => {
                "Wait until the game is fully installed. Then you can download Workshop items for it.".to_string()
            }
            _ => format!("Install {game_title} first. Workshop items go into the game's library folder."),
        };
        children.push(text(note).size(12).style(fg(MUTED)).into());
    } else if !downloadable && !collection {
        children.push(text("This Workshop item has no downloadable content.").size(12).style(fg(MUTED)).into());
    }

    children.push(divider());

    let facts = [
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
        ("Created", absolute_or_dash(item.time_created)),
    ];
    let mut fact_rows: Vec<Element<'a, Message>> = Vec::new();
    for (label, value) in facts {
        fact_rows.push(fact_row(label, value));
    }
    children.push(column(fact_rows).spacing(10).width(Length::Fill).into());

    children.push(divider());
    children.push(
        column![
            text("WORKSHOP ITEM").size(11).font(semibold()).style(fg(MUTED)),
            text(item.id.to_string())
                .size(12)
                .font(iced::Font::MONOSPACE)
                .style(fg(TEXT)),
        ]
        .spacing(4)
        .width(Length::Fill)
        .into(),
    );

    container(column(children).spacing(14).width(Length::Fill))
        .width(Length::Fill)
        .padding(24)
        .style(panel(24.0))
        .into()
}

fn fact_row<'a>(label: &'static str, value: String) -> Element<'a, Message> {
    row![
        text(label).size(14).style(fg(MUTED)),
        theme::space(Length::Fill, Length::Shrink),
        text(value).size(14).font(medium()).style(fg(TEXT)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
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

fn absolute_or_dash(unix: u32) -> String {
    let text = format_absolute_date(unix);
    if text.is_empty() {
        "—".to_string()
    } else {
        text
    }
}

fn more_like<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Option<Element<'a, Message>> {
    let suggestions: Vec<&WorkshopItem> = state
        .items
        .iter()
        .filter(|other| other.id != item.id && !other.is_collection())
        .take(4)
        .collect();
    if suggestions.is_empty() {
        return None;
    }
    let see_all = pill(
        "See all",
        Some(icons::ARROW_RIGHT),
        true,
        Kind::Ghost,
        Size::Sm,
        tokens,
        Some(Message::OpenBrowse),
    );
    let heading = row![
        text("More like this").size(20).font(bold()).style(fg(TEXT)),
        text("Mods that pair well with this one").size(14).style(fg(MUTED)),
        theme::space(Length::Fill, Length::Shrink),
        see_all,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let grid = responsive(move |size| {
        let cols = if size.width >= 980.0 {
            4
        } else if size.width >= 620.0 {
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
                    .spacing(GAP)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
            );
        }
        column(rows_out).spacing(GAP).width(Length::Fill).into()
    })
    .width(Length::Fill);
    Some(
        column![
            section(heading.into(), theme::padding4(0.0, PAD_X, 12.0, PAD_X)),
            section(grid.into(), theme::padding4(0.0, PAD_X, 24.0, PAD_X)),
        ]
        .width(Length::Fill)
        .into(),
    )
}

fn comments<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let count = state
        .comments
        .as_ref()
        .map(|comments| comments.total.max(comments.comments.len() as u32));
    let mut heading: Vec<Element<'a, Message>> = vec![text("Comments").size(20).font(bold()).style(fg(TEXT)).into()];
    if let Some(total) = count {
        heading.push(count_chip(fmt_count(total)));
    }
    heading.push(theme::space(Length::Fill, Length::Shrink).into());

    let voted_up = state.votes.get(&item.id).copied().unwrap_or(false);
    let voting = state.voting == Some(item.id);
    let vote_label = if voted_up {
        format!("Voted up · {}", fmt_count(item.votes_up))
    } else {
        format!("Vote up · {}", fmt_count(item.votes_up))
    };
    let vote_color = if voted_up { tokens.primary() } else { TEXT };
    let vote_button = AnimatedButton::new(
        row![
            icon(icons::THUMB_UP, 15.0, move |_t| vote_color),
            text(vote_label).size(13).font(semibold()).style(fg(vote_color)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(7.0, 12.0, 7.0, 12.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if voting { None } else { Some(Message::Vote(item.id, true)) })
    .style(button_style(Kind::Ghost, tokens));
    heading.push(vote_button.into());

    children.push(
        row(heading)
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into(),
    );

    if state.comments_loading && state.comments.is_none() {
        children.push(loading("Loading comments…", tokens));
        return column(children).spacing(12).width(Length::Fill).into();
    }
    if let Some(error) = &state.comments_error {
        if state.comments.is_none() {
            children.push(error_box(error, "Try again", Message::LoadComments(item.id), tokens));
            return column(children).spacing(12).width(Length::Fill).into();
        }
    }
    let Some(comment_list) = state.comments.as_ref() else {
        children.push(
            pill(
                "Load comments",
                None,
                false,
                Kind::Primary,
                Size::Md,
                tokens,
                Some(Message::LoadComments(item.id)),
            )
            .into(),
        );
        return column(children).spacing(12).width(Length::Fill).into();
    };

    if comment_list.can_post {
        let can_post = !state.comment_draft.trim().is_empty() && !state.comment_posting;
        let input = text_input("Write a comment…", &state.comment_draft)
            .on_input(Message::CommentDraftChanged)
            .on_submit(Message::PostComment)
            .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
            .size(14)
            .width(Length::Fill)
            .style(input_style(tokens, 12.0));
        let post = pill(
            if state.comment_posting { "Posting…" } else { "Post" },
            None,
            false,
            Kind::Primary,
            Size::Md,
            tokens,
            if can_post { Some(Message::PostComment) } else { None },
        );
        children.push(
            row![input, post]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into(),
        );
    } else {
        children.push(text("You cannot post comments on this item.").size(13).style(fg(MUTED)).into());
    }

    if comment_list.comments.is_empty() {
        children.push(text("No comments yet.").size(14).style(fg(MUTED)).into());
    } else {
        for comment in &comment_list.comments {
            children.push(comment_card(comment, tokens));
        }
    }

    let refresh = pill(
        if state.comments_loading {
            "Refreshing…"
        } else {
            "Refresh comments"
        },
        None,
        false,
        Kind::Ghost,
        Size::Sm,
        tokens,
        if state.comments_loading {
            None
        } else {
            Some(Message::LoadComments(item.id))
        },
    );
    children.push(container(refresh).width(Length::Fill).align_x(Alignment::Center).into());

    column(children).spacing(12).width(Length::Fill).into()
}

fn comment_card<'a>(comment: &'a WorkshopComment, tokens: Tokens) -> Element<'a, Message> {
    let avatar = container(icon(icons::USER, 15.0, move |_t| tokens.on_primary_container()))
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(tokens.primary_container())),
            border: Border {
                radius: 16.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
    let mut head: Vec<Element<'a, Message>> = vec![
        avatar.into(),
        text(format!("Steam user {}", comment.author))
            .size(14)
            .font(semibold())
            .style(fg(TEXT))
            .into(),
        text(format_date(comment.timestamp)).size(12).style(fg(MUTED)).into(),
        theme::space(Length::Fill, Length::Shrink).into(),
    ];
    if comment.upvotes != 0 {
        let votes = if comment.upvotes > 0 {
            format!("+{}", comment.upvotes)
        } else {
            comment.upvotes.to_string()
        };
        head.push(text(votes).size(12).font(semibold()).style(fg(tokens.primary())).into());
    }
    let card = column![
        row(head)
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        text(comment.text.clone()).size(14).style(fg(TEXT)).width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    container(card).width(Length::Fill).padding(20).style(panel(20.0)).into()
}

fn fallback<'a>(state: &'a State, item_id: u64, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if let Some(entry) = state.installed_entry(item_id) {
        children.push(
            text(format!(
                "Installed · {} on disk. The description is not loaded yet.",
                fmt_disk_bytes(entry.size)
            ))
            .size(14)
            .style(fg(MUTED))
            .into(),
        );
        let load = pill(
            "Load details",
            None,
            false,
            Kind::Primary,
            Size::Md,
            tokens,
            Some(Message::RetryDetails(item_id)),
        );
        let removing = state.removing == Some(item_id) || state.removing.is_some();
        let remove = pill(
            "Remove from disk",
            if removing { None } else { Some(icons::TRASH) },
            false,
            Kind::Danger,
            Size::Md,
            tokens,
            if removing { None } else { Some(Message::Remove(item_id)) },
        );
        children.push(row![load, remove].spacing(8).align_y(Alignment::Center).into());
    } else if state.details_requested.contains(&item_id) {
        children.push(loading("Loading the Workshop item…", tokens));
    } else {
        children.push(
            text("The details of this item could not be loaded. Press Load details to try again.")
                .size(14)
                .style(fg(MUTED))
                .into(),
        );
        children.push(
            pill(
                "Load details",
                None,
                false,
                Kind::Primary,
                Size::Md,
                tokens,
                Some(Message::RetryDetails(item_id)),
            )
            .into(),
        );
    }
    container(column(children).spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(24)
        .style(panel(24.0))
        .into()
}
