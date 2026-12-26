//! Shared building blocks for the library list, the downloads cards and
//! the big detail panel: cover art, status pills and the animated wave
//! progress readouts.

use iced::widget::{column, container, image, row, text};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use crate::data::art;
use crate::data::model::{metrics_text, Game, InstallStatus, Progress};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::Pop;
use crate::widgets::wave_progress::WaveProgress;

/// A rounded portrait cover image at a fixed size (a plain rounded panel
/// when this build has no art for the game).
pub fn cover<'a, M: 'a>(art_cache: &art::ArtCache, game: &Game, width: f32, height: f32) -> Element<'a, M> {
    match art_cache.cover(game) {
        // `Fill` keeps the drawn image exactly inside its rounded box (a
        // `Cover` image draws larger than its box for non-matching aspect
        // ratios and could bleed into neighbouring text while scrolling).
        Some(handle) => image(handle)
            .width(Length::Fixed(width))
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Fill)
            .border_radius(10.0)
            .into(),
        None => container(theme::space(Length::Fixed(width), Length::Fixed(height)))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: 10.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    }
}

pub fn dot<'a, M: 'a>(color: Color, size: f32) -> Element<'a, M> {
    container(theme::space(Length::Fixed(size), Length::Fixed(size)))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border { radius: (size / 2.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// Short status label used in chips, rows and properties.
pub fn status_label(status: &InstallStatus) -> String {
    match status {
        InstallStatus::NotInstalled => "Not installed".into(),
        InstallStatus::Queued => "Queued".into(),
        InstallStatus::Installing { progress } => format!("Downloading · {}%", progress.percent_floor()),
        InstallStatus::Verifying { progress } => format!("Checking files · {}%", progress.percent_floor()),
        InstallStatus::Updating { progress } => format!("Updating · {}%", progress.percent_floor()),
        InstallStatus::Paused { progress } => format!("Paused · {}%", progress.percent_floor()),
        InstallStatus::Installed { .. } => "Installed".into(),
        InstallStatus::Launching => "Starting…".into(),
        InstallStatus::Running => "Running".into(),
        InstallStatus::Failed { .. } => "Failed".into(),
    }
}

/// The small status pill (24 px high) used in the list and on cards.
pub fn status_chip<'a, M: 'a>(status: &InstallStatus, tokens: Tokens) -> Element<'a, M> {
    let label = status_label(status);
    let (role, dot_color, text_color): (theme::Role, Color, Option<Color>) = match status {
        InstallStatus::NotInstalled => (theme::Role::Neutral, theme::OUTLINE, None),
        InstallStatus::Queued => (theme::Role::Neutral, theme::WARNING, None),
        InstallStatus::Installing { .. } | InstallStatus::Verifying { .. } | InstallStatus::Updating { .. } => {
            (theme::Role::Accent, tokens.primary(), None)
        }
        InstallStatus::Paused { .. } => (theme::Role::Warning, theme::WARNING, None),
        InstallStatus::Installed { .. } => (theme::Role::Neutral, theme::SUCCESS, None),
        InstallStatus::Launching => (theme::Role::Accent, tokens.primary(), None),
        InstallStatus::Running => (theme::Role::Success, theme::SUCCESS, Some(theme::SUCCESS)),
        InstallStatus::Failed { .. } => (theme::Role::Danger, theme::ERROR, None),
    };
    let inner = row![dot(dot_color, 7.0), text(label).size(12).style(move |_t: &Theme| iced::widget::text::Style {
        color: Some(text_color.unwrap_or(theme::ON_SURFACE_VARIANT))
    })]
    .spacing(6)
    .align_y(Alignment::Center);
    let style = theme::chip_style(role, tokens);
    container(inner).height(Length::Fixed(24.0)).padding([0, 9]).align_y(Alignment::Center).style(move |t: &Theme| style(t)).into()
}

/// The status pill on top of the hero banner: translucent dark glass with a
/// light border, readable on any artwork.
pub fn status_chip_hero<'a, M: 'a>(status: &InstallStatus, tokens: Tokens) -> Element<'a, M> {
    let label = status_label(status);
    let (dot_color, fg) = match status {
        InstallStatus::Installed { .. } => (theme::SUCCESS, Color::from_rgb(1.0, 1.0, 1.0)),
        InstallStatus::Running => (theme::SUCCESS, theme::hex(0xb9f5c2)),
        InstallStatus::Installing { .. } | InstallStatus::Verifying { .. } | InstallStatus::Updating { .. } | InstallStatus::Launching => {
            (tokens.primary(), theme::hex(0xcfe4ff))
        }
        InstallStatus::Paused { .. } => (theme::WARNING, theme::hex(0xffe0a8)),
        InstallStatus::Queued => (theme::WARNING, theme::hex(0xe2e2ea)),
        _ => (theme::OUTLINE, theme::hex(0xd8d8e0)),
    };
    let inner = row![dot(dot_color, 7.0), text(label).size(12).style(move |_t: &Theme| iced::widget::text::Style {
        color: Some(fg)
    })]
    .spacing(6)
    .align_y(Alignment::Center);
    container(inner)
        .height(Length::Fixed(24.0))
        .padding([0, 10])
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(Color { a: 0.62, ..theme::BACKGROUND })),
            border: Border { color: Color { a: 0.14, ..Color::WHITE }, width: 1.0, radius: 8.0.into() },
            ..container::Style::default()
        })
        .into()
}

/// One animated row in the library sidebar list: cover thumbnail, title and
/// status line, and a trailing mini wave (downloading) or play glyph
/// (running). Selection moves the accent bar in with a spring pop.
#[allow(clippy::too_many_arguments)] // one helper for all parts of a row.
pub fn library_row<'a, M: Clone + 'a>(
    art_cache: &art::ArtCache,
    game: &Game,
    selected: bool,
    paused: bool,
    has_update: bool,
    now_secs: f32,
    tokens: Tokens,
    on_select: M,
) -> Element<'a, M> {
    let (subtitle, dot_color, accent_sub): (String, Color, bool) = match &game.status {
        InstallStatus::Installing { progress } => {
            (format!("Downloading · {}%", progress.percent_floor()), theme::OUTLINE, true)
        }
        InstallStatus::Verifying { progress } => {
            (format!("Checking files · {}%", progress.percent_floor()), theme::OUTLINE, true)
        }
        InstallStatus::Updating { progress } => {
            (format!("Updating · {}%", progress.percent_floor()), theme::OUTLINE, true)
        }
        InstallStatus::Paused { progress } => {
            (format!("Paused · {}%", progress.percent_floor()), theme::WARNING, false)
        }
        InstallStatus::Queued => ("Queued".to_string(), theme::WARNING, false),
        InstallStatus::Launching => ("Starting…".to_string(), theme::OUTLINE, true),
        InstallStatus::Running => ("Running".to_string(), theme::SUCCESS, true),
        InstallStatus::Installed { .. } if has_update => {
            (format!("Update available · {}", game.size_label), tokens.primary(), true)
        }
        InstallStatus::Installed { .. } => {
            (format!("Installed · {}", game.size_label), theme::SUCCESS, false)
        }
        InstallStatus::Failed { .. } => ("Failed".to_string(), theme::ERROR, false),
        InstallStatus::NotInstalled => ("Not installed".to_string(), theme::OUTLINE, false),
    };
    let sub_color = if accent_sub { tokens.primary() } else { theme::ON_SURFACE_VARIANT };

    let trailing: Element<'a, M> = match &game.status {
        InstallStatus::Running => icon(icons::PLAY, 15.0, |_| theme::SUCCESS).into(),
        InstallStatus::Installing { progress }
        | InstallStatus::Verifying { progress }
        | InstallStatus::Updating { progress }
        | InstallStatus::Paused { progress } => {
            WaveProgress::new(progress.fraction())
                .mini()
                .paused(paused)
                .at(now_secs)
                .primary(tokens.primary())
                .track(tokens.secondary_container())
                .view(Length::Fixed(56.0), Some(10.0))
        }
        _ => theme::space(Length::Fixed(0.0), Length::Shrink).into(),
    };

    let body = row![
        cover(art_cache, game, 40.0, 60.0),
        column![
            text(game.name.clone()).size(14).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            row![
                dot(dot_color, 6.0),
                text(subtitle)
                    .size(12)
                    .style(move |_t: &Theme| iced::widget::text::Style { color: Some(sub_color) }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(2)
        .width(Length::Fill),
        trailing,
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let button = AnimatedButton::new(body)
        .width(Length::Fill)
        .padding(theme::padding4(7.0, 10.0, 7.0, 7.0))
        .clip_radius(14.0)
        .on_press(on_select)
        .style(theme::button_style::plain_row(selected));

    let bar_color = tokens.primary();
    let bar: Element<'a, M> = container(theme::space(Length::Fixed(3.0), Length::Fixed(30.0)))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bar_color)),
            border: Border { radius: 2.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into();
    let bar = Pop::new(bar, selected);

    row![container(bar).width(Length::Fixed(3.0)), button]
        .align_y(Alignment::Center)
        .into()
}

/// Wave bar + metrics line for a download (detail panel / downloads card).
pub fn install_progress<'a, M: 'a>(
    progress: &Progress,
    size_label: &str,
    paused: bool,
    now_secs: f32,
    tokens: Tokens,
) -> Element<'a, M> {
    column![
        WaveProgress::new(progress.fraction())
            .paused(paused)
            .at(now_secs)
            .primary(tokens.primary())
            .track(tokens.secondary_container())
            .muted(theme::OUTLINE)
            .view(Length::Fill, None),
        text(metrics_text(progress, size_label, paused))
            .size(12)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    ]
    .spacing(9)
    .into()
}

