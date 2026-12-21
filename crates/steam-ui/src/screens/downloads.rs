//! The downloads screen: every game that's installing, queued, or has an
//! update pending, in one place - the same information the library detail
//! panel shows per-game, just gathered into a queue view the way Steam's
//! own "Downloads" page works, with a pause/resume toggle per item.
//!
//! Pausing here only flips [`InstallStatus::Installing`] to
//! [`InstallStatus::Queued`] (the library screen's ticker already skips
//! anything that isn't `Installing`/`Launching`, so a queued item simply
//! stops advancing) - there's no real download to actually suspend yet.

use std::collections::HashMap;

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};

use crate::data::model::{AppId, Game, InstallStatus, Progress};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::game_tile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    PauseResumeToggled(AppId),
    CancelRequested(AppId),
    UpdateRequested(AppId),
    /// The header's "Alles pauzeren"/"Alles hervatten" toggle - pauses
    /// every `Installing` item at once, or resumes every paused one,
    /// whichever the button is currently showing.
    PauseAllToggled,
}

pub fn view<'a>(games: &'a [Game], paused_progress: &'a HashMap<AppId, Progress>, tokens: Tokens) -> Element<'a, Message> {
    let active: Vec<&Game> = games
        .iter()
        .filter(|g| {
            matches!(
                g.status,
                InstallStatus::Installing { .. } | InstallStatus::Queued | InstallStatus::UpdateAvailable { .. }
            )
        })
        .collect();

    let any_installing = active.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. }));

    let mut header = row![
        icon(icons::DOWNLOADS, 20.0, move |_t| tokens.primary()),
        text("Downloads").size(22).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
        theme::space(Length::Fill, Length::Shrink),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    if !active.is_empty() {
        let (label, glyph) = if any_installing { ("Alles pauzeren", icons::PAUSE) } else { ("Alles hervatten", icons::PLAY) };
        header = header.push(
            button(row![icon(glyph, 14.0, move |_t| tokens.on_secondary_container()), text(label).size(13)].spacing(8).align_y(Alignment::Center))
                .padding([10, 18])
                .on_press(Message::PauseAllToggled)
                .style(theme::button_style::tonal(tokens)),
        );
    }

    let body: Element<'_, Message> = if active.is_empty() {
        container(
            column![
                icon(icons::CHECK, 32.0, theme::color::success),
                text("Niets in de wachtrij").size(15),
                text("Alles is up-to-date.").size(12).style(|t: &iced::Theme| {
                    iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                }),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
    } else {
        scrollable(
            column(active.into_iter().map(|g| download_row(g, paused_progress, tokens)).collect::<Vec<_>>())
                .spacing(10)
                .padding([4, 4]),
        )
        .height(Length::Fill)
        .into()
    };

    let storage = storage_card(tokens);

    container(column![header, body, storage].spacing(20))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(32)
        .style(theme::surface::base)
        .into()
}

fn download_row<'a>(game: &'a Game, paused_progress: &'a HashMap<AppId, Progress>, tokens: Tokens) -> Element<'a, Message> {
    let id = game.app_id;
    let is_paused = matches!(game.status, InstallStatus::Queued);

    let progress_or_label: Element<'_, Message> = match &game.status {
        InstallStatus::Installing { progress } => {
            column![
                game_tile::install_progress(progress, false, tokens),
            ]
            .into()
        }
        InstallStatus::Queued => {
            if let Some(progress) = paused_progress.get(&id) {
                game_tile::install_progress(progress, true, tokens)
            } else {
                text("Gepauzeerd")
                    .size(12)
                    .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .into()
            }
        }
        InstallStatus::UpdateAvailable { .. } => text("Update klaar om te installeren")
            .size(12)
            .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::warning(t)) })
            .into(),
        _ => theme::space(Length::Shrink, Length::Shrink).into(),
    };

    let percent: Element<'_, Message> = if let InstallStatus::Installing { progress } = &game.status {
        text(format!("{:.0}%", progress.fraction() * 100.0))
            .size(22)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
            .into()
    } else {
        theme::space(Length::Shrink, Length::Shrink).into()
    };

    let controls: Element<'_, Message> = if matches!(game.status, InstallStatus::UpdateAvailable { .. }) {
        button(text("Bijwerken").size(13))
            .padding([8, 14])
            .on_press(Message::UpdateRequested(id))
            .style(theme::button_style::tonal(tokens))
            .into()
    } else {
        let (resume_label, resume_icon) = if is_paused { ("Hervatten", icons::PLAY) } else { ("Pauzeren", icons::PAUSE) };
        row![
            button(
                row![icon(resume_icon, 14.0, move |_t| tokens.on_secondary_container()), text(resume_label).size(13)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .padding([8, 16])
            .on_press(Message::PauseResumeToggled(id))
            .style(theme::button_style::tonal(tokens)),
            button(row![icon(icons::CLOSE, 14.0, |_t| theme::ERROR), text("Annuleren").size(13)].spacing(8).align_y(Alignment::Center))
                .padding([8, 16])
                .on_press(Message::CancelRequested(id))
                .style(theme::button_style::outlined_danger),
        ]
        .spacing(10)
        .into()
    };

    let top = row![
        game_tile::cover(game, 64.0, 84.0),
        column![
            text(game.name.clone()).size(16).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
            game_tile::status_chip(&game.status, tokens),
        ]
        .spacing(6)
        .width(Length::Fill),
        percent,
    ]
    .spacing(16)
    .align_y(Alignment::Center);

    let content = column![top, progress_or_label, row![theme::space(Length::Fill, Length::Shrink), controls]]
        .spacing(14)
        .padding(16);

    container(content).width(Length::Fill).style(theme::surface::card).into()
}

fn storage_card<'a>(tokens: Tokens) -> Element<'a, Message> {
    let used_fraction = 0.77_f32;
    container(
        row![
            icon(icons::DISK, 16.0, theme::color::muted),
            column![
                text("Schijfruimte").size(13),
                iced::widget::progress_bar(0.0..=1.0, used_fraction).girth(Length::Fixed(6.0)).style(move |_t: &iced::Theme| {
                    iced::widget::progress_bar::Style {
                        background: iced::Background::Color(tokens.secondary_container()),
                        bar: iced::Background::Color(tokens.primary()),
                        border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
                    }
                }),
                text("214 GB vrij van 1 TB").size(11).style(|t: &iced::Theme| iced::widget::text::Style {
                    color: Some(theme::color::muted(t))
                }),
            ]
            .spacing(8)
            .width(Length::Fill),
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::surface::card)
    .into()
}
