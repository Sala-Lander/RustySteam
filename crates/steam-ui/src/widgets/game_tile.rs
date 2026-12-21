//! The pieces shared between the library sidebar row, the downloads
//! screen's cards and the big detail hero panel: real cover/hero artwork
//! (see `data::art`) and the small status pill that reports install state
//! everywhere it's shown.

use iced::widget::{button, column, container, image, row, text};
use iced::{Alignment, ContentFit, Element, Length, Theme};

use crate::data::model::{Game, InstallStatus};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::wave_progress::WaveProgress;

/// A rounded-corner portrait cover image, `width` wide at its natural
/// 2:3-ish aspect ratio (a fixed height keeps every row/card the same
/// shape regardless of a given cover's real proportions).
pub fn cover<'a, M: 'a>(game: &Game, width: f32, height: f32) -> Element<'a, M> {
    image(game.art.cover.clone())
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .content_fit(ContentFit::Cover)
        .border_radius(10.0)
        .into()
}

/// The wide hero banner image for the library detail panel.
pub fn hero<'a, M: 'a>(game: &Game) -> Element<'a, M> {
    image(game.art.hero.clone())
        .width(Length::Fill)
        .height(Length::Fixed(252.0))
        .content_fit(ContentFit::Cover)
        .border_radius(20.0)
        .into()
}

/// A small filled circle, tinted per status - the reference's
/// `.status-chip .dot`/`.game-row .dot`: plain color, never an icon
/// glyph.
fn dot<'a, M: 'a>(color: iced::Color) -> Element<'a, M> {
    container(theme::space(Length::Fixed(7.0), Length::Fixed(7.0)))
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(color)),
            border: iced::Border { radius: 3.5.into(), ..iced::Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// The small "Geïnstalleerd" / "Update beschikbaar" / ... pill. The
/// reference only ever tints the dot and (for an actively "hot" state
/// like downloading/playing) the chip's own background - a plain
/// "Geïnstalleerd" chip stays neutral, just with a green dot.
pub fn status_chip<'a, M: 'a>(status: &InstallStatus, tokens: Tokens) -> Element<'a, M> {
    let (role, dot_color, label): (theme::Role, iced::Color, String) = match status {
        InstallStatus::NotInstalled => (theme::Role::Neutral, theme::OUTLINE, "Niet geïnstalleerd".into()),
        InstallStatus::Queued => (theme::Role::Warning, theme::WARNING, "In wachtrij".into()),
        InstallStatus::Installing { progress } => {
            (theme::Role::Accent, tokens.primary(), format!("Downloaden - {:.0}%", progress.fraction() * 100.0))
        }
        InstallStatus::Installed { .. } => (theme::Role::Neutral, theme::SUCCESS, "Geïnstalleerd".into()),
        InstallStatus::UpdateAvailable { .. } => (theme::Role::Warning, theme::WARNING, "Update beschikbaar".into()),
        InstallStatus::Launching => (theme::Role::Accent, tokens.primary(), "Starten...".into()),
        InstallStatus::Running => (theme::Role::Success, theme::SUCCESS, "Actief".into()),
        InstallStatus::Failed { .. } => (theme::Role::Danger, theme::ERROR, "Mislukt".into()),
    };

    container(row![dot(dot_color), text(label).size(12)].spacing(6).align_y(Alignment::Center))
        .padding([4.0, 10.0])
        .style(theme::chip_style(role, tokens))
        .into()
}

/// One row in the library sidebar list: cover thumbnail, title + status
/// dot line, and (when installed/running) a small checkmark/play trailing
/// icon - matches the mock-up's `.game-row`.
pub fn library_row<'a, M: Clone + 'a>(game: &Game, selected: bool, tokens: Tokens, on_select: M) -> Element<'a, M> {
    let subtitle = match (&game.status, &game.last_played) {
        (InstallStatus::Installing { progress }, _) => {
            format!("Downloaden - {:.0}%", progress.fraction() * 100.0)
        }
        (InstallStatus::Running, _) => "Actief".to_string(),
        (_, Some(when)) => format!("Gespeeld: {when}"),
        (InstallStatus::Installed { .. }, None) => "Geïnstalleerd".to_string(),
        _ => game.kind.clone(),
    };
    let dot_color = match &game.status {
        InstallStatus::Installing { .. } | InstallStatus::Launching => tokens.primary(),
        InstallStatus::Running | InstallStatus::Installed { .. } => theme::SUCCESS,
        _ => theme::OUTLINE,
    };

    // Only a running game gets a trailing play glyph; the reference
    // leaves every other row (including a plain "Geïnstalleerd" one)
    // without a trailing icon at all, except a downloading row, which
    // gets a fixed-width mini wave instead.
    let trailing: Element<'a, M> = match &game.status {
        InstallStatus::Running => icon(icons::PLAY, 14.0, theme::color::success).into(),
        InstallStatus::Installing { progress } => WaveProgress::new(progress.fraction(), tokens).mini().view(),
        _ => theme::space(Length::Fixed(14.0), Length::Fixed(14.0)).into(),
    };

    let body = row![
        cover(game, 44.0, 58.0),
        column![
            text(game.name.clone()).size(14),
            row![
                container(theme::space(Length::Fixed(6.0), Length::Fixed(6.0))).style(move |_t: &Theme| {
                    container::Style {
                        background: Some(iced::Background::Color(dot_color)),
                        border: iced::Border { radius: 3.0.into(), ..iced::Border::default() },
                        ..container::Style::default()
                    }
                }),
                text(subtitle).size(11).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(3),
        theme::space(Length::Fill, Length::Shrink),
        trailing,
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .padding(theme::padding4(7.0, 10.0, 7.0, 7.0));

    let selected_bar_color = if selected { tokens.primary() } else { iced::Color::TRANSPARENT };
    let selected_bar: Element<'a, M> = container(theme::space(Length::Fixed(3.0), Length::Fixed(30.0)))
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(selected_bar_color)),
            border: iced::Border { radius: 2.0.into(), ..iced::Border::default() },
            ..container::Style::default()
        })
        .into();

    let row_el = row![
        selected_bar,
        button(body)
            .width(Length::Fill)
            .padding(0)
            .on_press(on_select)
            .style(move |t: &Theme, status| {
                if selected {
                    let s = theme::surface::selected(t);
                    iced::widget::button::Style {
                        background: s.background,
                        text_color: s.text_color.unwrap_or(theme::ON_SURFACE),
                        border: s.border,
                        ..iced::widget::button::Style::default()
                    }
                } else {
                    theme::button_style::plain_row(t, status)
                }
            }),
    ]
    .align_y(Alignment::Center);

    row_el.into()
}

/// A slim animated progress bar + "x.x GB / y.y GB - z MB/s" readout, used
/// in the detail hero panel and downloads cards while a mock install is
/// running.
pub fn install_progress<'a, M: 'a>(progress: &crate::data::model::Progress, paused: bool, tokens: Tokens) -> Element<'a, M> {
    column![
        WaveProgress::new(progress.fraction(), tokens).paused(paused).view(),
        text(format!(
            "{} / {} - {}/s",
            human_bytes(progress.bytes_done),
            human_bytes(progress.bytes_total),
            if paused { "gepauzeerd".to_string() } else { format!("{}", human_bytes(progress.bytes_per_sec)) }
        ))
        .size(11)
        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    ]
    .spacing(8)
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
