//! A circular initial-letter avatar with a small online/offline status
//! dot in its bottom-right corner - used by the nav rail's user chip, the
//! settings "Account" card, and the login screen's "welcome back" card.
//!
//! There's no profile picture to fetch yet (same seam as everything else
//! in `data::mock`), so this draws the mock-up's own fallback: a tonal
//! circle with the account's first letter, exactly like the reference's
//! `.avatar`/`.login-avatar` - just without an actual photo behind it.

use iced::widget::{container, stack, text};
use iced::{Alignment, Element, Length};

use crate::theme::{self, Tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Online,
    Offline,
    /// No dot at all - the login card's avatar, before any session exists.
    None,
}

pub fn avatar<'a, M: 'a>(initial: &str, size: f32, presence: Presence, tokens: Tokens) -> Element<'a, M> {
    let circle = container(
        text(initial.to_string())
            .size(size * 0.42)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
            .style(move |_t: &iced::Theme| iced::widget::text::Style { color: Some(tokens.on_primary_container()) }),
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

    let dot_size = (size * 0.3).max(10.0);
    let dot_color = if presence == Presence::Online { theme::SUCCESS } else { theme::OUTLINE };
    let dot = container(theme::space(Length::Shrink, Length::Shrink))
        .width(Length::Fixed(dot_size))
        .height(Length::Fixed(dot_size))
        .style(move |_t: &iced::Theme| iced::widget::container::Style {
            background: Some(iced::Background::Color(dot_color)),
            border: iced::Border { color: theme::SURFACE_CONTAINER, width: 2.0, radius: (dot_size / 2.0).into() },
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
