use iced::widget::{column, container, row, Row};
use iced::{Alignment, Element, Length};

use crate::data::model::{metrics_text, CompletedItem, Game, InstallStatus, Progress};
use crate::icons;

use super::parts::{self, Badge, RightHint, Variant, CARD, CARD_HIGH, MUTED, SIDE, TEXT, WARNING_FG};
use super::{download_pauseable, download_percent, Ctx, Message, State};

const CARD_W: f32 = 192.0;
const CARD_H: f32 = 108.0;
const BAR_W: f32 = 1728.0;

pub(super) fn view<'a>(ui: parts::Ui, state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Message> {
    let (focus_row, focus_col) = state.focus().slot();
    let tab_focus = if focus_row == 0 { Some(focus_col) } else { None };
    let active = ctx.library.active_download();
    let paused_any = ctx.library.paused_any();

    let mut head_row: Row<'a, Message> = Row::new()
        .push(parts::label(ui, "Downloads", 32.0, 700, TEXT))
        .push(parts::gap(Length::Fill, Length::Shrink))
        .align_y(Alignment::Center);
    if active.is_some() {
        let (label, glyph) = if paused_any {
            ("Resume all", icons::PLAY)
        } else {
            ("Pause all", icons::PAUSE)
        };
        head_row = head_row.push(parts::button(
            ui,
            label,
            Variant::Secondary,
            false,
            focus_row == 1,
            1,
            0,
            Some(glyph),
            false,
        ));
    }
    let head = container(head_row)
        .padding(ui.pad(20.0, SIDE, 16.0, SIDE))
        .width(Length::Fill);

    let mut children: Vec<Element<'a, Message>> = vec![
        parts::top_bar(ui, state.active_tab(), tab_focus, ctx.account),
        head.into(),
    ];

    let queued = ctx.library.queued();
    let completed = ctx.library.completed();
    if active.is_none() && queued.is_empty() && completed.is_empty() {
        children.push(parts::empty(ui, "No downloads in progress."));
    } else {
        let mut body: Vec<Element<'a, Message>> = Vec::new();
        if let Some(game) = active {
            body.push(active_card(ui, ctx, game));
            let pauseable = download_pauseable(game);
            let paused = matches!(game.status, InstallStatus::Paused { .. });
            let mut buttons: Row<'a, Message> = Row::new().spacing(ui.f(16.0)).align_y(Alignment::Center);
            if pauseable {
                let (label, glyph) = if paused { ("Resume", icons::PLAY) } else { ("Pause", icons::PAUSE) };
                buttons = buttons.push(parts::button(
                    ui,
                    label,
                    Variant::Primary,
                    true,
                    focus_row == 2 && focus_col == 0,
                    2,
                    0,
                    Some(glyph),
                    false,
                ));
                buttons = buttons.push(parts::button(
                    ui,
                    "Cancel",
                    Variant::Secondary,
                    true,
                    focus_row == 2 && focus_col == 1,
                    2,
                    1,
                    Some(icons::CLOSE),
                    false,
                ));
            } else {
                buttons = buttons.push(parts::button(
                    ui,
                    "Cancel",
                    Variant::Secondary,
                    true,
                    focus_row == 2 && focus_col == 0,
                    2,
                    0,
                    Some(icons::CLOSE),
                    false,
                ));
            }
            body.push(buttons.into());
        }
        if !queued.is_empty() {
            body.push(parts::label(ui, "Up next", 20.0, 700, TEXT).into());

            const MAX_QUEUE_ROWS: usize = 3;
            for game in queued.iter().take(MAX_QUEUE_ROWS) {
                body.push(queue_row(ui, game));
            }
            if queued.len() > MAX_QUEUE_ROWS {
                body.push(
                    parts::label(
                        ui,
                        format!("+{} more in the desktop app", queued.len() - MAX_QUEUE_ROWS),
                        16.0,
                        400,
                        MUTED,
                    )
                    .into(),
                );
            }
        }
        if !completed.is_empty() {
            let title = format!("Completed today · {}", completed.len());
            body.push(parts::label(ui, title, 20.0, 700, TEXT).into());
            body.push(completed_row(ui, completed));
        }
        children.push(
            container(column(body).spacing(ui.f(20.0)).width(Length::Fill))
                .padding(ui.pad(4.0, SIDE, 0.0, SIDE))
                .width(Length::Fill)
                .into(),
        );
        children.push(container(parts::gap(Length::Fill, Length::Fill)).height(Length::Fill).into());
    }

    children.push(parts::hints(
        ui,
        &[("A", "Pause / Resume"), ("X", "Cancel"), ("B", "Back")],
        RightHint::Back,
    ));
    parts::page(children)
}

fn progress_of(game: &Game) -> Option<&Progress> {
    match &game.status {
        InstallStatus::Installing { progress }
        | InstallStatus::Verifying { progress }
        | InstallStatus::Updating { progress }
        | InstallStatus::Paused { progress } => Some(progress),
        _ => None,
    }
}

fn active_card<'a>(ui: parts::Ui, ctx: &Ctx<'a>, game: &'a Game) -> Element<'a, Message> {
    let paused = matches!(game.status, InstallStatus::Paused { .. });
    let status = match game.status {
        InstallStatus::Installing { .. } => "Downloading",
        InstallStatus::Verifying { .. } => "Verifying",
        InstallStatus::Updating { .. } => "Updating",
        InstallStatus::Paused { .. } => "Paused",
        InstallStatus::Queued => "Queued",
        _ => "Active",
    };
    let art = parts::art(ui, ctx.library, game, CARD_W, CARD_H, 12.0, 12.0, false);
    let title_row = row![
        parts::label(ui, game.name.clone(), 24.0, 700, TEXT),
        parts::key_pill(ui, status),
    ]
    .spacing(ui.f(12.0))
    .align_y(Alignment::Center);
    let progress = progress_of(game);
    let pct = download_percent(game);
    let metrics = match progress {
        Some(progress) => metrics_text(progress, &game.size_label, paused),
        None => format!("{pct}% · {}", game.size_label),
    };
    let info = column![title_row, parts::label(ui, metrics, 16.0, 400, MUTED)]
        .spacing(ui.f(8.0))
        .width(Length::Fill);
    let top = row![art, info]
        .spacing(ui.f(24.0))
        .align_y(Alignment::Center)
        .width(Length::Fill);
    let fraction = progress.map(|p| p.fraction()).unwrap_or(0.0);
    let fill = if paused { WARNING_FG } else { ui.primary() };
    let card = column![top, parts::progress(ui, fraction, BAR_W, 12.0, fill)]
        .spacing(ui.f(24.0))
        .width(Length::Fill);
    container(card)
        .padding(ui.pad_all(32.0))
        .width(Length::Fill)
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(CARD)),
            border: iced::Border { radius: ui.f(28.0).into(), ..iced::Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn queue_row<'a>(ui: parts::Ui, game: &'a Game) -> Element<'a, Message> {
    container(
        row![
            parts::label(ui, game.name.clone(), 18.0, 600, TEXT),
            parts::gap(Length::Fill, Length::Shrink),
            parts::label(ui, game.size_label.clone(), 16.0, 400, MUTED),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .padding(ui.pad(14.0, 24.0, 14.0, 24.0))
    .width(Length::Fill)
    .style(move |_t: &Theme| container::Style {
        background: Some(iced::Background::Color(CARD_HIGH)),
        border: iced::Border { radius: ui.f(16.0).into(), ..iced::Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn completed_row<'a>(ui: parts::Ui, completed: &'a [CompletedItem]) -> Element<'a, Message> {
    let mut cards: Row<'a, Message> = Row::new().spacing(ui.f(24.0));
    for item in completed.iter().take(4) {
        let body = column![
            parts::badge(ui, Badge::Installed),
            parts::label(ui, item.title.clone(), 18.0, 600, TEXT),
            parts::label(ui, item.size_label.clone(), 15.0, 400, MUTED),
        ]
        .spacing(ui.f(8.0))
        .width(Length::Fill);
        let card = container(body)
            .padding(ui.pad_all(24.0))
            .width(ui.fixed(430.0))
            .style(move |_t: &Theme| container::Style {
                background: Some(iced::Background::Color(CARD)),
                border: iced::Border { radius: ui.f(24.0).into(), ..iced::Border::default() },
                ..container::Style::default()
            });
        cards = cards.push(card);
    }
    cards.into()
}

use iced::Theme;
