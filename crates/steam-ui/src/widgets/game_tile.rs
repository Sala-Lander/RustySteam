//! The pieces shared between the library sidebar row and the big detail
//! hero panel: a colored "cover" placeholder standing in for real game
//! artwork (nothing fetches box art yet - see `data::mock`'s doc comment),
//! and the small status pill that reports install state everywhere it's
//! shown.

use iced::widget::{button, column, container, progress_bar, row, text};
use iced::{Alignment, Color, Element, Length, Theme};

use crate::data::model::{Game, InstallStatus, TileAccent};
use crate::icons::{self, icon};
use crate::theme;

pub fn accent_color(theme: &Theme, accent: TileAccent) -> Color {
    let p = theme.extended_palette();
    match accent {
        TileAccent::Primary => p.primary.base.color,
        TileAccent::Success => p.success.base.color,
        TileAccent::Warning => p.warning.base.color,
        TileAccent::Danger => p.danger.base.color,
    }
}

/// A square, tinted placeholder "cover" showing the game's first letter -
/// stands in for real header/library art until a later phase fetches it.
pub fn cover<'a, M: 'a>(game: &Game, size: f32) -> Element<'a, M> {
    let accent = game.accent;
    let label = game.initial();
    container(
        text(label)
            .size(size * 0.42)
            .font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            })
            .style(move |t: &Theme| iced::widget::text::Style {
                color: Some(accent_color(t, accent)),
            }),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(move |t: &Theme| {
        let base = accent_color(t, accent);
        iced::widget::container::Style {
            background: Some(iced::Background::Color(Color { a: 0.16, ..base })),
            border: iced::Border {
                radius: 10.0.into(),
                ..iced::Border::default()
            },
            ..iced::widget::container::Style::default()
        }
    })
    .into()
}

/// The small "Geïnstalleerd" / "Update beschikbaar" / ... pill, with an
/// icon matching its semantic role.
pub fn status_chip<'a, M: 'a>(status: &InstallStatus) -> Element<'a, M> {
    let (role, icon_bytes, label): (theme::Role, &'static [u8], String) = match status {
        InstallStatus::NotInstalled => (theme::Role::Neutral, icons::DOWNLOADS, "Niet geïnstalleerd".into()),
        InstallStatus::Queued => (theme::Role::Neutral, icons::DOWNLOADS, "In wachtrij".into()),
        InstallStatus::Installing { progress } => (
            theme::Role::Neutral,
            icons::DOWNLOADS,
            format!("Installeren - {:.0}%", progress.fraction() * 100.0),
        ),
        InstallStatus::Installed { .. } => (theme::Role::Success, icons::CHECK, "Geïnstalleerd".into()),
        InstallStatus::UpdateAvailable { .. } => {
            (theme::Role::Warning, icons::DOWNLOADS, "Update beschikbaar".into())
        }
        InstallStatus::Launching => (theme::Role::Neutral, icons::PLAY, "Starten...".into()),
        InstallStatus::Running => (theme::Role::Success, icons::PLAY, "Actief".into()),
        InstallStatus::Failed { .. } => (theme::Role::Danger, icons::WARNING, "Mislukt".into()),
    };

    let color_fn: fn(&Theme) -> Color = match role {
        theme::Role::Success => theme::color::success,
        theme::Role::Warning => theme::color::warning,
        theme::Role::Danger => theme::color::danger,
        theme::Role::Neutral => theme::color::muted,
    };

    container(
        row![icon(icon_bytes, 12.0, color_fn), text(label).size(12)]
            .spacing(6)
            .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .style(theme::surface::chip(role))
    .into()
}

/// One row in the library sidebar list.
pub fn library_row<'a, M: Clone + 'a>(game: &Game, selected: bool, on_select: M) -> Element<'a, M> {
    let subtitle = match &game.last_played {
        Some(when) => format!("Gespeeld: {when}"),
        None => game.kind.clone(),
    };

    let body = row![
        cover(game, 40.0),
        column![
            text(game.name.clone()).size(14),
            text(subtitle).size(11).style(|t: &Theme| iced::widget::text::Style {
                color: Some(theme::color::muted(t))
            }),
        ]
        .spacing(2),
        theme::space(Length::Fill, Length::Shrink),
        if game.status.is_installed_or_better() {
            icon(icons::CHECK, 14.0, theme::color::success).into()
        } else {
            Element::<'a, M>::from(theme::space(Length::Fixed(14.0), Length::Fixed(14.0)))
        },
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .padding([8, 10]);

    button(body)
        .width(Length::Fill)
        .padding(0)
        .on_press(on_select)
        .style(move |t: &Theme, status| {
            if selected {
                let s = theme::surface::selected(t);
                iced::widget::button::Style {
                    background: s.background,
                    text_color: s.text_color.unwrap_or(t.extended_palette().background.base.text),
                    border: s.border,
                    ..iced::widget::button::Style::default()
                }
            } else {
                theme::button_style::icon(false)(t, status)
            }
        })
        .into()
}

/// A slim progress bar + "x.x GB / y.y GB - z MB/s" readout, used in the
/// detail hero panel while a mock install is running.
pub fn install_progress<'a, M: 'a>(progress: &crate::data::model::Progress) -> Element<'a, M> {
    column![
        progress_bar(0.0..=1.0, progress.fraction()).girth(Length::Fixed(6.0)).style(theme::progress_style),
        text(format!(
            "{} / {} - {}/s",
            human_bytes(progress.bytes_done),
            human_bytes(progress.bytes_total),
            human_bytes(progress.bytes_per_sec)
        ))
        .size(11)
        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    ]
    .spacing(6)
    .into()
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
