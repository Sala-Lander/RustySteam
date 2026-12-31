use iced::widget::{column, container, image, row, Column, Row};
use iced::{Alignment, Border, ContentFit, Element, Length, Theme};

use crate::data::model::{fmt_disk_bytes, Game, WorkshopItem, WorkshopSort};
use crate::icons::{self, icon};

use super::parts::{self, Badge, RightHint, CARD_HIGH, MUTED, SIDE, TEXT};
use super::{
    game_badge, game_meta, workshop_picker_games, Ctx, Message, State, Tab, UiAction, WorkshopFilter,
};

const TILE_W: f32 = 430.0;
const TILE_GAP: f32 = 24.0;
const COLS: usize = 4;

const SORTS: [(WorkshopSort, &str); 4] = [
    (WorkshopSort::Trend, "Popular"),
    (WorkshopSort::MostSubscribed, "Most subscribed"),
    (WorkshopSort::Recent, "Recent"),
    (WorkshopSort::Collections, "Collections"),
];

pub(super) fn view<'a>(ui: parts::Ui, state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Message> {
    let (focus_row, focus_col) = state.focus().slot();
    let tab_focus = if focus_row == 0 { Some(focus_col) } else { None };
    if state.workshop_picking() || ctx.workshop.game().is_none() {
        return picker_view(ui, state, ctx, focus_row, focus_col, tab_focus);
    }
    let game_title = state
        .game()
        .and_then(|id| ctx.library.game(id))
        .map(|game| game.name.clone())
        .unwrap_or_else(|| "No game chosen".to_string());
    let subtitle = format!("{game_title} · mods and collections from the community");

    let refresh_body = container(
        row![
            icon(icons::SYNC, ui.f(18.0), move |_t| TEXT),
            parts::label(ui, "Refresh", 16.0, 600, TEXT),
        ]
        .spacing(ui.f(10.0))
        .align_y(Alignment::Center),
    )
    .padding(ui.pad(10.0, 18.0, 10.0, 18.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(iced::Background::Color(CARD_HIGH)),
        border: Border { radius: ui.f(999.0).into(), ..Border::default() },
        ..container::Style::default()
    });
    let refresh = iced::widget::mouse_area(parts::focus_wrap(ui, false, 4.0, 999.0, refresh_body))
        .on_press(Message::Action(UiAction::Tertiary));
    let titles = column![
        parts::label(ui, "Workshop", 32.0, 700, TEXT),
        parts::label(ui, subtitle, 16.0, 400, MUTED),
    ]
    .spacing(ui.f(4.0))
    .width(Length::Fill);
    let head = container(
        row![titles, refresh]
            .spacing(ui.f(16.0))
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(ui.pad(20.0, SIDE, 12.0, SIDE))
    .width(Length::Fill);

    let mut chips: Row<'a, Message> = Row::new().spacing(ui.f(12.0)).align_y(Alignment::Center);
    for (index, (sort, label)) in SORTS.iter().enumerate() {
        chips = chips.push(parts::pill(
            ui,
            label,
            ctx.workshop.sort() == *sort,
            focus_row == 1 && focus_col == index,
            1,
            index,
        ));
    }
    chips = chips.push(parts::gap(ui.fixed(12.0), ui.fixed(1.0)));
    chips = chips.push(parts::pill(
        ui,
        "Games",
        false,
        focus_row == 1 && focus_col == 4,
        1,
        4,
    ));
    let chips_box = container(chips)
        .padding(ui.pad(0.0, SIDE, 16.0, SIDE))
        .width(Length::Fill);

    let mut children: Vec<Element<'a, Message>> = vec![
        parts::top_bar(ui, Tab::Workshop, tab_focus, ctx.account),
        head.into(),
        chips_box.into(),
    ];

    if ctx.workshop.list_loading() && ctx.workshop.items().is_empty() {
        children.push(parts::empty(ui, "Loading Workshop…"));
    } else if ctx.workshop.list_error().is_some() && ctx.workshop.items().is_empty() {
        children.push(parts::empty(
            ui,
            "Could not load the Workshop. Press Y (or Refresh) to try again.",
        ));
    } else if ctx.workshop.items().is_empty() {
        children.push(parts::empty(ui, "No Workshop items found for this game."));
    } else {
        children.push(grid(ui, ctx, focus_row, focus_col));
    }
    children.push(container(parts::gap(Length::Fill, Length::Fill)).height(Length::Fill).into());
    children.push(parts::hints(
        ui,
        &[
            ("A", "Subscribe"),
            ("X", "Download"),
            ("Y", "Refresh"),
            ("B", "Back"),
            ("LB / RB", "Switch tab"),
        ],
        RightHint::Back,
    ));
    parts::page(children)
}

fn picker_view<'a>(
    ui: parts::Ui,
    state: &'a State,
    ctx: &Ctx<'a>,
    focus_row: usize,
    focus_col: usize,
    tab_focus: Option<usize>,
) -> Element<'a, Message> {
    let titles = column![
        parts::label(ui, "Workshop", 32.0, 700, TEXT),
        parts::label(
            ui,
            "Choose a game · mods and collections from the community",
            16.0,
            400,
            MUTED
        ),
    ]
    .spacing(ui.f(4.0))
    .width(Length::Fill);
    let head = container(titles)
        .padding(ui.pad(20.0, SIDE, 12.0, SIDE))
        .width(Length::Fill);

    let filter = state.workshop_filter();
    let mut chips: Row<'a, Message> = Row::new().spacing(ui.f(12.0)).align_y(Alignment::Center);
    for (index, option) in WorkshopFilter::ALL.iter().enumerate() {
        chips = chips.push(parts::pill(
            ui,
            option.label(),
            filter == *option,
            focus_row == 1 && focus_col == index,
            1,
            index,
        ));
    }
    if ctx.workshop.has_game() {
        let back_index = WorkshopFilter::ALL.len();
        chips = chips.push(parts::gap(ui.fixed(12.0), ui.fixed(1.0)));
        chips = chips.push(parts::pill(
            ui,
            "Back to game",
            false,
            focus_row == 1 && focus_col == back_index,
            1,
            back_index,
        ));
    }
    let chips_box = container(chips)
        .padding(ui.pad(0.0, SIDE, 16.0, SIDE))
        .width(Length::Fill);

    let mut children: Vec<Element<'a, Message>> = vec![
        parts::top_bar(ui, Tab::Workshop, tab_focus, ctx.account),
        head.into(),
        chips_box.into(),
    ];
    let games = workshop_picker_games(ctx.library, filter);
    if games.is_empty() {
        let message = if ctx.library.games().is_empty() {
            "Your library is empty. Sign in and load your games first."
        } else {
            "No games match this filter."
        };
        children.push(parts::empty(ui, message));
    } else {
        children.push(picker_grid(ui, state, ctx, &games, focus_row, focus_col));
    }
    children.push(container(parts::gap(Length::Fill, Length::Fill)).height(Length::Fill).into());
    children.push(parts::hints(
        ui,
        &[("A", "Choose"), ("B", "Back"), ("LB / RB", "Switch tab")],
        RightHint::Back,
    ));
    parts::page(children)
}

fn grid<'a>(ui: parts::Ui, ctx: &Ctx<'a>, focus_row: usize, focus_col: usize) -> Element<'a, Message> {
    let items = ctx.workshop.items();
    let focused_grid_row = if focus_row >= 2 { focus_row - 2 } else { 0 };
    let first_row = focused_grid_row.saturating_sub(1);
    let first_index = first_row * COLS;
    let last_index = (first_index + 2 * COLS).min(items.len());
    let inner = TILE_W - 6.0;
    let art_h = inner / 1.7778;

    let mut rows: Column<'a, Message> = Column::new().spacing(ui.f(24.0));
    let mut index = first_index;
    while index < last_index {
        let mut tiles: Row<'a, Message> = Row::new().spacing(ui.f(TILE_GAP));
        for _ in 0..COLS {
            let Some(item) = items.get(index) else {
                break;
            };
            let row_index = 2 + index / COLS;
            let col_index = index % COLS;
            let preview = preview_art(ui, ctx, item, inner, art_h, 21.0);
            let badge_kind = if ctx.workshop.has_item_update(item) {
                Some(Badge::Update)
            } else if ctx.workshop.is_installed(item.id) {
                Some(Badge::Installed)
            } else if ctx.workshop.is_subscribed(item.id) {
                Some(Badge::Subscribed)
            } else {
                None
            };
            let mut meta = format!("{} subscribers", fmt_short(item.subscriptions));
            if item.file_size > 0 {
                meta.push_str(&format!(" · {}", fmt_disk_bytes(item.file_size)));
            }
            tiles = tiles.push(parts::tile(
                ui,
                TILE_W,
                focus_row == row_index && focus_col == col_index,
                preview,
                badge_kind,
                item.title.as_str(),
                meta,
                row_index,
                col_index,
            ));
            index += 1;
        }
        rows = rows.push(tiles);
    }
    container(rows).padding(ui.pad(0.0, SIDE, 0.0, SIDE)).width(Length::Fill).into()
}

fn picker_grid<'a>(
    ui: parts::Ui,
    state: &'a State,
    ctx: &Ctx<'a>,
    games: &[&'a Game],
    focus_row: usize,
    focus_col: usize,
) -> Element<'a, Message> {
    let focused_grid_row = if focus_row >= 2 { focus_row - 2 } else { 0 };
    let first_row = focused_grid_row.saturating_sub(1);
    let first_index = first_row * COLS;
    let last_index = (first_index + 2 * COLS).min(games.len());
    let inner = TILE_W - 6.0;
    let art_h = inner / 1.7778;

    let mut rows: Column<'a, Message> = Column::new().spacing(ui.f(24.0));
    let mut index = first_index;
    while index < last_index {
        let mut tiles: Row<'a, Message> = Row::new().spacing(ui.f(TILE_GAP));
        for _ in 0..COLS {
            let Some(game) = games.get(index) else {
                break;
            };
            let row_index = 2 + index / COLS;
            let col_index = index % COLS;
            let art = parts::art(ui, ctx.library, game, inner, art_h, 21.0, 0.0, true);
            let badge_kind = if state.game() == Some(game.app_id) {
                Some(Badge::OpenNow)
            } else {
                game_badge(game, ctx.library)
            };
            tiles = tiles.push(parts::tile(
                ui,
                TILE_W,
                focus_row == row_index && focus_col == col_index,
                art,
                badge_kind,
                game.name.as_str(),
                game_meta(game),
                row_index,
                col_index,
            ));
            index += 1;
        }
        rows = rows.push(tiles);
    }
    container(rows).padding(ui.pad(0.0, SIDE, 0.0, SIDE)).width(Length::Fill).into()
}

fn preview_art<'a>(
    ui: parts::Ui,
    ctx: &Ctx<'a>,
    item: &'a WorkshopItem,
    width: f32,
    height: f32,
    radius_top: f32,
) -> Element<'a, Message> {
    let radius = iced::border::Radius {
        top_left: ui.f(radius_top),
        top_right: ui.f(radius_top),
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    if let Some(path) = ctx.workshop.image_path(&item.preview_url) {
        return image(ctx.workshop.art().file(path))
            .width(ui.fixed(width))
            .height(ui.fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into();
    }
    let failed = item.preview_url.trim().is_empty() || ctx.workshop.image_failed(&item.preview_url);
    let (glyph, caption) = if failed {
        (icons::SCREENSHOT, "No preview")
    } else {
        (icons::SCREENSHOT, "Loading preview…")
    };
    let body = column![icon(glyph, ui.f(22.0), move |_t| MUTED), parts::label(ui, caption, 12.0, 400, MUTED)]
        .spacing(ui.f(6.0))
        .align_x(Alignment::Center);
    container(body)
        .width(ui.fixed(width))
        .height(ui.fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(CARD_HIGH)),
            border: Border { radius, ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn fmt_short(value: u32) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 10_000 {
        format!("{:.0}k", value as f64 / 1_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}
