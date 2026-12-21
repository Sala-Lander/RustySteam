//! A circular initial-letter avatar with a small presence dot in its
//! bottom-right corner - used by the nav rail's user chip, profile menu,
//! settings account card and the login "welcome back" card.

use iced::widget::{container, stack, text};
use iced::{Alignment, Color, Element, Length};

use crate::theme::{self, Tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Online,
    Away,
    DoNotDisturb,
    Invisible,
    Offline,
    /// No dot at all (the login card's avatar).
    None,
}

impl Presence {
    /// The statuses offered in the profile menu.
    pub const SELECTABLE: [Presence; 4] = [
        Presence::Online,
        Presence::Away,
        Presence::DoNotDisturb,
        Presence::Invisible,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Presence::Online => "Online",
            Presence::Away => "Afwezig",
            Presence::DoNotDisturb => "Niet storen",
            Presence::Invisible => "Onzichtbaar",
            Presence::Offline => "Offline",
            Presence::None => "",
        }
    }

    pub fn color(self) -> Color {
        match self {
            Presence::Online => theme::SUCCESS,
            Presence::Away => theme::WARNING,
            Presence::DoNotDisturb => theme::ERROR,
            Presence::Invisible | Presence::Offline | Presence::None => theme::OUTLINE,
        }
    }
}

pub fn avatar<'a, M: 'a>(initial: &str, size: f32, presence: Presence, tokens: Tokens) -> Element<'a, M> {
    let circle = container(
        text(initial.to_string())
            .size(size * 0.42)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
            .style(move |_t: &iced::Theme| iced::widget::text::Style {
                color: Some(tokens.on_primary_container()),
            }),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(move |_t: &iced::Theme| iced::widget::container::Style {
        background: Some(iced::Background::Color(tokens.primary_container())),
        border: iced::Border { radius: (size / 2.0).into(), ..iced::Border::default() },
        ..iced::widget::container::Style::default()
    });

    if presence == Presence::None {
        return circle.into();
    }

    let dot_size = (size * 0.32).max(10.0);
    let dot_color = presence.color();
    let ring = if size >= 44.0 { 2.5 } else { 2.0 };
    let dot = container(theme::space(Length::Shrink, Length::Shrink))
        .width(Length::Fixed(dot_size))
        .height(Length::Fixed(dot_size))
        .style(move |_t: &iced::Theme| iced::widget::container::Style {
            background: Some(iced::Background::Color(dot_color)),
            border: iced::Border { color: theme::SURFACE_CONTAINER, width: ring, radius: (dot_size / 2.0 + ring).into() },
            ..iced::widget::container::Style::default()
        });

    stack![
        circle,
        container(dot)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .align_x(Alignment::End)
            .align_y(Alignment::End),
    ]
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}
