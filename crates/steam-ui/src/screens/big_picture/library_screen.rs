use iced::widget::{column, container, Column, Row};
use iced::{Alignment, Element, Length};

use super::parts::{self, RightHint, SIDE};
use super::{filtered_games, game_badge, game_meta, Ctx, LibraryFilter, Message, State};

const TILE_W: f32 = 339.2;
const TILE_GAP: f32 = 24.0;
const COLS: usize = 5;

pub(super) fn view<'a>(ui: parts::Ui, state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Message> {
    let (focus_row, focus_col) = state.focus().slot();
    let tab_focus = if focus_row == 0 { Some(focus_col) } else { None };
    let list = filtered_games(ctx.library, state.filter(), state.sort_desc());
    let mut children: Vec<Element<'a, Message>> = vec![parts::top_bar(ui, state.active_tab(), tab_focus, ctx.account)];
    children.push(head(ui, state, focus_row, focus_col));
    if list.is_empty() {
        children.push(parts::empty(ui, "No games match this filter."));
    } else {
        children.push(grid(ui, ctx, &list, focus_row, focus_col));
    }
    children.push(container(parts::gap(Length::Fill, Length::Fill)).height(Length::Fill).into());
    children.push(parts::hints(
        ui,
        &[
            ("A", "Open"),
            ("X", "Details"),
            ("Y", "Workshop"),
            ("B", "Back"),
            ("LB / RB", "Switch tab"),
        ],
        RightHint::Back,
    ));
    parts::page(children)
}

fn head<'a>(ui: parts::Ui, state: &'a State, focus_row: usize, focus_col: usize) -> Element<'a, Message> {
    let mut chips: Row<'a, Message> = Row::new().spacing(ui.f(12.0)).align_y(Alignment::Center);
    for (index, filter) in LibraryFilter::ALL.iter().enumerate() {
        chips = chips.push(parts::pill(
            ui,
            filter.label(),
            state.filter() == *filter,
            focus_row == 1 && focus_col == index,
            1,
            index,
        ));
    }
    chips = chips.push(parts::pill(
        ui,
        if state.sort_desc() { "Sort: Z–A" } else { "Sort: A–Z" },
        false,
        focus_row == 1 && focus_col == 3,
        1,
        3,
    ));
    let block = column![parts::label(ui, "Library", 32.0, 700, parts::TEXT), chips]
        .spacing(ui.f(16.0))
        .width(Length::Fill);
    container(block)
        .padding(ui.pad(20.0, SIDE, 20.0, SIDE))
        .width(Length::Fill)
        .into()
}

fn grid<'a>(
    ui: parts::Ui,
    ctx: &Ctx<'a>,
    list: &[&'a crate::data::model::Game],
    focus_row: usize,
    focus_col: usize,
) -> Element<'a, Message> {
    let focused_grid_row = if focus_row >= 2 { focus_row - 2 } else { usize::MAX };
    let first_row = focused_grid_row.saturating_sub(1);
    let first_index = first_row * COLS;
    let last_index = (first_index + 2 * COLS).min(list.len());
    let inner = TILE_W - 6.0;
    let art_h = inner / 1.7778;

    let mut rows: Column<'a, Message> = Column::new().spacing(ui.f(24.0));
    let mut index = first_index;
    while index < last_index {
        let mut tiles: Row<'a, Message> = Row::new().spacing(ui.f(TILE_GAP));
        for _ in 0..COLS {
            let Some(game) = list.get(index) else {
                break;
            };
            let row_index = 2 + index / COLS;
            let col_index = index % COLS;
            let art = parts::art(ui, ctx.library, game, inner, art_h, 21.0, 0.0, false);
            tiles = tiles.push(parts::tile(
                ui,
                TILE_W,
                focus_row == row_index && focus_col == col_index,
                art,
                game_badge(game, ctx.library),
                game.name.as_str(),
                game_meta(game),
                row_index,
                col_index,
            ));
            index += 1;
        }
        rows = rows.push(tiles);
    }
    container(rows)
        .padding(ui.pad(0.0, SIDE, 0.0, SIDE))
        .width(Length::Fill)
        .into()
}
