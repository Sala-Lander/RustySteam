use iced::widget::{column, container, row, stack, Row};
use iced::widget::Column;
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use super::parts::{self, RightHint, Variant, MUTED, SIDE, TEXT, WHITE};
use super::{game_badge, play_label, Ctx, Message, State, Tab};

const BG_H: f32 = 760.0;
const CARD_W: f32 = 430.0;

pub(super) fn view<'a>(ui: parts::Ui, state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Message> {
    let Some(game) = state.game().and_then(|id| ctx.library.game(id)) else {
        return parts::page(vec![
            parts::top_bar(ui, state.active_tab(), None, ctx.account),
            parts::empty(ui, "This game is no longer in your library."),
        ]);
    };
    let (focus_row, focus_col) = state.focus().slot();

    let background = parts::art(ui, ctx.library, game, parts::CANVAS_W, BG_H, 0.0, 0.0, true);
    let fade = container(parts::gap(Length::Fill, Length::Fill))
        .width(ui.fixed(parts::CANVAS_W))
        .height(ui.fixed(BG_H))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Gradient(iced::Gradient::Linear(
                iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                    .add_stop(0.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.20 })
                    .add_stop(0.42, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.78 })
                    .add_stop(1.0, parts::BG),
            ))),
            ..container::Style::default()
        });

    let back_text = match state.active_tab() {
        Tab::Library => "Back to Library",
        _ => "Back to Home",
    };
    let back = parts::button(
        ui,
        back_text,
        Variant::Ghost,
        false,
        focus_row == 0,
        0,
        0,
        Some(crate::icons::BACK),
        false,
    );

    let mut title_block: Vec<Element<'a, Message>> = vec![parts::label(ui, game.name.clone(), 64.0, 800, WHITE).into()];
    let mut badge_row: Row<'a, Message> = Row::new().spacing(ui.f(10.0)).align_y(Alignment::Center);
    if let Some(kind) = game_badge(game, ctx.library) {
        badge_row = badge_row.push(parts::badge(ui, kind));
    }
    if !game.genre.is_empty() {
        badge_row = badge_row.push(parts::label(ui, game.genre.clone(), 16.0, 500, MUTED));
    }
    title_block.push(badge_row.into());
    let facts: Vec<&str> = [
        game.developer.as_str(),
        game.playtime.as_str(),
        game.last_played.as_str(),
        game.size_label.as_str(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty() && *part != "—")
    .collect();
    title_block.push(parts::label(ui, facts.join(" · "), 18.0, 500, MUTED).into());

    let (play_text, play_icon) = play_label(game, ctx.library);
    let actions = row![
        parts::button(ui, play_text, Variant::Primary, true, focus_row == 1 && focus_col == 0, 1, 0, Some(play_icon), false),
        parts::button(
            ui,
            "Workshop",
            Variant::Secondary,
            true,
            focus_row == 1 && focus_col == 1,
            1,
            1,
            Some(crate::icons::WORKSHOP),
            false
        ),
        parts::button(
            ui,
            "Store page",
            Variant::Secondary,
            true,
            focus_row == 1 && focus_col == 2,
            1,
            2,
            Some(crate::icons::STORE),
            false
        ),
        parts::button(
            ui,
            "Screenshots",
            Variant::Secondary,
            true,
            focus_row == 1 && focus_col == 3,
            1,
            3,
            Some(crate::icons::SCREENSHOT),
            false
        ),
    ]
    .spacing(ui.f(16.0))
    .align_y(Alignment::Center);

    let (subscribed, installed, updates) = ctx.workshop.counts();
    let playtime_sub = if game.playtime_minutes > 0 {
        format!("{} minutes played", game.playtime_minutes)
    } else {
        "Not played yet".to_string()
    };
    let (download_value, download_sub) = match ctx.library.active_download() {
        Some(active) => {
            let pct = crate::screens::big_picture::download_percent(active);
            (format!("{pct}%"), active.name.clone())
        }
        None => ("Up to date".to_string(), "Nothing in the queue".to_string()),
    };
    let friends_playing = ctx
        .friends
        .iter()
        .filter(|friend| friend.playing_app == Some(game.app_id) && friend.presence.is_online())
        .count();
    let cards = row![
        parts::info_card(
            ui,
            CARD_W,
            "PLAYTIME",
            game.playtime.clone(),
            playtime_sub,
            false,
            None
        ),
        parts::info_card(
            ui,
            CARD_W,
            "WORKSHOP",
            format!("{installed} installed"),
            format!("{subscribed} subscribed · {updates} updates"),
            focus_row == 2 && focus_col == 0,
            Some((2, 0))
        ),
        parts::info_card(
            ui,
            CARD_W,
            "DOWNLOADS",
            download_value,
            download_sub,
            focus_row == 2 && focus_col == 1,
            Some((2, 1))
        ),
        parts::info_card(
            ui,
            CARD_W,
            "FRIENDS",
            format!("{friends_playing} playing"),
            "Friends in this game".to_string(),
            false,
            None
        ),
    ]
    .spacing(ui.f(24.0))
    .align_y(Alignment::Start);

    let description = game.description.trim();
    let description = if description.is_empty() {
        "No description available for this game.".to_string()
    } else {
        shorten_description(description, 900)
    };
    let about = container(
        container(
            column![
                parts::label(ui, "ABOUT THIS GAME", 12.0, 600, MUTED),
                parts::label(ui, description, 17.0, 400, TEXT).width(Length::Fill),
            ]
            .spacing(ui.f(10.0))
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .clip(true)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(ui.pad(24.0, 28.0, 24.0, 28.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.62 })),
        border: Border {
            color: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 },
            width: ui.f(1.0),
            radius: ui.f(24.0).into(),
        },
        ..container::Style::default()
    });

    let info = column![
        row![back].align_y(Alignment::Center),
        parts::gap(Length::Fill, Length::Fixed(ui.f(220.0))),
        Column::with_children(title_block).spacing(ui.f(14.0)).width(Length::Fill),
        parts::gap(Length::Fill, Length::Fixed(ui.f(28.0))),
        actions,
        parts::gap(Length::Fill, Length::Fixed(ui.f(36.0))),
        cards,
        parts::gap(Length::Fill, Length::Fixed(ui.f(24.0))),
        about,
    ]
    .spacing(0)
    .width(Length::Fill)
    .height(Length::Fill);

    let overlay = column![
        container(info)
            .padding(ui.pad(32.0, SIDE, 0.0, SIDE))
            .width(Length::Fill)
            .height(Length::Fill),
        parts::hints(
            ui,
            &[
                ("A", play_text),
                ("X", "Workshop"),
                ("Y", "Store page"),
                ("B", "Back"),
            ],
            RightHint::Tag("BIG PICTURE"),
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .height(Length::Fill);

    let page = stack![background, fade, overlay]
        .width(ui.fixed(parts::CANVAS_W))
        .height(ui.fixed(parts::CANVAS_H));
    container(page)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn shorten_description(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let mut out: String = clean.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}
