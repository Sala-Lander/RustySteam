use iced::widget::{column, container, row, stack, Row};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use super::parts::{self, RightHint, Variant, MUTED, SIDE, WHITE};
use super::{game_badge, game_meta, play_label, recent_games, Ctx, Message, State};

const HERO_W: f32 = 1792.0;
const HERO_H: f32 = 420.0;

const TILE_W: f32 = 430.0;
const TILE_GAP: f32 = 24.0;

pub(super) fn view<'a>(ui: parts::Ui, state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Message> {
    let (focus_row, focus_col) = state.focus().slot();
    let tab_focus = if focus_row == 0 { Some(focus_col) } else { None };
    let mut children: Vec<Element<'a, Message>> = vec![parts::top_bar(ui, state.active_tab(), tab_focus, ctx.account)];
    let games = recent_games(ctx.library);

    let primary_label = games
        .first()
        .map(|game| play_label(game, ctx.library).0)
        .unwrap_or("Play");
    if games.is_empty() {
        children.push(parts::empty(ui, "No games in your library yet."));
    } else {
        children.push(hero(ui, ctx, games[0], focus_row == 1, focus_col));
        children.push(shelf(ui, ctx, &games, focus_row == 2, focus_col));
        children.push(container(parts::gap(Length::Fill, Length::Fill)).height(Length::Fill).into());
    }
    children.push(parts::hints(
        ui,
        &[
            ("A", primary_label),
            ("X", "Details"),
            ("Y", "Workshop"),
            ("B", "Back"),
            ("LB / RB", "Switch tab"),
        ],
        RightHint::Exit,
    ));
    parts::page(children)
}

fn hero<'a>(ui: parts::Ui, ctx: &Ctx<'a>, game: &'a crate::data::model::Game, focus_row: bool, focus_col: usize) -> Element<'a, Message> {
    let base = parts::art(ui, ctx.library, game, HERO_W, HERO_H, 28.0, 28.0, true);
    let scrim = container(parts::gap(Length::Fill, Length::Fill))
        .width(ui.fixed(HERO_W))
        .height(ui.fixed(HERO_H))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Gradient(iced::Gradient::Linear(
                iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                    .add_stop(0.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.95 })
                    .add_stop(0.55, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 })
                    .add_stop(1.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.08 }),
            ))),
            border: Border { radius: ui.f(28.0).into(), ..Border::default() },
            ..container::Style::default()
        });

    let (play_text, play_icon) = play_label(game, ctx.library);
    let meta = if game.developer.is_empty() {
        game_meta(game)
    } else {
        format!("{} · {}", game_meta(game), game.developer)
    };
    let buttons = row![
        parts::button(ui, play_text, Variant::Primary, true, focus_row && focus_col == 0, 1, 0, Some(play_icon), false),
        parts::button(
            ui,
            "Game details",
            Variant::Secondary,
            true,
            focus_row && focus_col == 1,
            1,
            1,
            Some(crate::icons::LIBRARY),
            false
        ),
        parts::button(
            ui,
            "Workshop",
            Variant::Secondary,
            true,
            focus_row && focus_col == 2,
            1,
            2,
            Some(crate::icons::WORKSHOP),
            false
        ),
    ]
    .spacing(ui.f(16.0))
    .align_y(Alignment::Center);

    let info = column![
        row![parts::badge(ui, parts::Badge::ContinuePlaying)].align_y(Alignment::Center),
        parts::label(ui, game.name.clone(), 56.0, 800, WHITE),
        parts::label(ui, meta, 18.0, 500, MUTED),
        buttons,
    ]
    .spacing(ui.f(16.0))
    .width(ui.fixed(760.0));
    let content = container(info)
        .height(ui.fixed(HERO_H))
        .padding(ui.pad(0.0, 0.0, 0.0, 48.0))
        .align_y(Alignment::Center);

    let hero_stack = stack![base, scrim, content]
        .width(ui.fixed(HERO_W))
        .height(ui.fixed(HERO_H));
    let frame = container(hero_stack)
        .width(ui.fixed(HERO_W))
        .height(ui.fixed(HERO_H))
        .style(move |_t: &Theme| container::Style {
            border: Border {
                color: Color { r: 0.24, g: 0.23, b: 0.27, a: 1.0 },
                width: ui.f(1.5),
                radius: ui.f(28.0).into(),
            },
            ..container::Style::default()
        });
    container(frame)
        .padding(ui.pad(8.0, SIDE, 0.0, SIDE))
        .width(Length::Fill)
        .into()
}

fn shelf<'a>(ui: parts::Ui, ctx: &Ctx<'a>, games: &[&'a crate::data::model::Game], focus_row: bool, focus_col: usize) -> Element<'a, Message> {
    let n = games.len();
    let start = focus_col.saturating_sub(3).min(n.saturating_sub(4));
    let inner = TILE_W - 6.0;
    let art_h = inner / 1.7778;
    let mut tiles: Row<'a, Message> = Row::new().spacing(ui.f(TILE_GAP));
    for (index, game) in games.iter().enumerate().skip(start).take(4) {
        let art = parts::art(ui, ctx.library, game, inner, art_h, 21.0, 0.0, false);
        tiles = tiles.push(parts::tile(
            ui,
            TILE_W,
            focus_row && focus_col == index,
            art,
            game_badge(game, ctx.library),
            game.name.as_str(),
            game_meta(game),
            2,
            index,
        ));
    }
    let head = parts::section_head(
        ui,
        "Recent games",
        format!("{} games · sorted by recent", n),
        vec![
            parts::key_pill(ui, "LB / RB"),
            parts::label(ui, "Switch tab", 16.0, 400, MUTED).into(),
        ],
    );
    let body = container(tiles)
        .padding(ui.pad(0.0, SIDE, 0.0, SIDE))
        .width(Length::Fill);
    column![head, body].width(Length::Fill).into()
}
