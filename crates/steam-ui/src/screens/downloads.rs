//! The downloads screen: every game that's installing, queued, or has an
//! update pending, in one place - the same information the library detail
//! panel shows per-game, just gathered into a queue view the way Steam's
//! own "Downloads" page works, with a pause/resume toggle per item.
//!
//! Pausing here only flips [`InstallStatus::Installing`] to
//! [`InstallStatus::Queued`] (the library screen's ticker already skips
//! anything that isn't `Installing`/`Launching`, so a queued item simply
//! stops advancing) - there's no real download to actually suspend yet.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};

use crate::data::model::{AppId, Game, InstallStatus};
use crate::icons::{self, icon};
use crate::theme;
use crate::widgets::game_tile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    PauseResumeToggled(AppId),
    CancelRequested(AppId),
    UpdateRequested(AppId),
}

pub fn view<'a>(games: &'a [Game]) -> Element<'a, Message> {
    let active: Vec<&Game> = games
        .iter()
        .filter(|g| {
            matches!(
                g.status,
                InstallStatus::Installing { .. } | InstallStatus::Queued | InstallStatus::UpdateAvailable { .. }
            )
        })
        .collect();

    let header = row![
        icon(icons::DOWNLOADS, 20.0, theme::color::primary),
        text("Downloads").size(22),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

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
            column(active.into_iter().map(download_row).collect::<Vec<_>>())
                .spacing(10)
                .padding([4, 4]),
        )
        .height(Length::Fill)
        .into()
    };

    container(column![header, body].spacing(20))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(32)
        .style(theme::surface::base)
        .into()
}

fn download_row(game: &Game) -> Element<'_, Message> {
    let id = game.app_id;
    let is_paused = matches!(game.status, InstallStatus::Queued);

    let progress_or_label: Element<'_, Message> = match &game.status {
        InstallStatus::Installing { progress } => game_tile::install_progress(progress),
        InstallStatus::Queued => text("Gepauzeerd")
            .size(12)
            .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into(),
        InstallStatus::UpdateAvailable { .. } => text("Update klaar om te installeren")
            .size(12)
            .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::warning(t)) })
            .into(),
        _ => theme::space(Length::Shrink, Length::Shrink).into(),
    };

    let controls: Element<'_, Message> = if matches!(game.status, InstallStatus::UpdateAvailable { .. }) {
        button(text("Bijwerken").size(13))
            .padding([8, 14])
            .on_press(Message::UpdateRequested(id))
            .style(theme::button_style::tonal)
            .into()
    } else {
        row![
            button(icon(
                if is_paused { icons::PLAY } else { icons::MINIMIZE },
                14.0,
                theme::color::muted
            ))
            .padding(8)
            .on_press(Message::PauseResumeToggled(id))
            .style(theme::button_style::icon(false)),
            button(icon(icons::CLOSE, 14.0, theme::color::muted))
                .padding(8)
                .on_press(Message::CancelRequested(id))
                .style(theme::button_style::icon(true)),
        ]
        .spacing(4)
        .into()
    };

    let row_content = row![
        game_tile::cover(game, 48.0),
        column![text(game.name.clone()).size(14), progress_or_label]
            .spacing(6)
            .width(Length::Fill),
        controls,
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .padding(12);

    container(row_content)
        .width(Length::Fill)
        .style(theme::surface::raised)
        .into()
}
