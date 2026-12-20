//! The custom, OS-chrome-free title bar (`window::Settings::decorations =
//! false` in `main.rs`) - the single biggest visual signal that this is a
//! dedicated game client and not just another bordered desktop window, and
//! the reason the whole window surface can be drawn in one consistent
//! near-black instead of whatever accent color Windows itself picks for
//! its title bars.
//!
//! This module only draws the bar and reports *intent* ([`Message`]); it
//! never touches a [`iced::window::Id`] itself - `app.rs` owns the id (it
//! only exists once the window has actually opened) and turns each
//! [`Message`] into the matching `iced::window::{drag, minimize,
//! toggle_maximize, close}` task.

use iced::widget::{button, mouse_area, row, text};
use iced::{Alignment, Element, Length};

use crate::icons::{self, icon};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// The bar's empty space was pressed - start an OS window drag.
    DragStart,
    Minimize,
    ToggleMaximize,
    Close,
}

const BAR_HEIGHT: f32 = 40.0;
const ICON_SIZE: f32 = 13.0;
const BUTTON_SIZE: f32 = 46.0;

pub fn title_bar<'a>(subtitle: Option<&str>, maximized: bool) -> Element<'a, Message> {
    let brand = row![
        icon(icons::LIBRARY, 16.0, theme::color::primary),
        text("RustySteam").size(13).font(iced::Font {
            weight: iced::font::Weight::Medium,
            ..iced::Font::DEFAULT
        }),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let brand: Element<'_, Message> = match subtitle {
        Some(s) if !s.is_empty() => row![
            brand,
            text("/").size(13).style(|t: &iced::Theme| iced::widget::text::Style {
                color: Some(theme::color::muted(t))
            }),
            text(s.to_string()).size(13),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
        _ => brand.into(),
    };

    // The empty middle strip is what the OS actually treats as "the title
    // bar" for dragging - a mouse_area over it issues `Message::DragStart`
    // on press, which `app.rs` turns into `window::drag(id)`.
    let drag_region = mouse_area(
        iced::widget::container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .on_press(Message::DragStart);

    let controls = row![
        window_button(icons::MINIMIZE, Message::Minimize, false),
        window_button(
            if maximized { icons::RESTORE } else { icons::MAXIMIZE },
            Message::ToggleMaximize,
            false
        ),
        window_button(icons::CLOSE, Message::Close, true),
    ];

    let content = row![
        iced::widget::container(brand)
            .padding([0, 16])
            .align_y(Alignment::Center)
            .height(Length::Fill),
        drag_region,
        controls,
    ]
    .align_y(Alignment::Center)
    .height(Length::Fixed(BAR_HEIGHT));

    iced::widget::container(content)
        .width(Length::Fill)
        .height(Length::Fixed(BAR_HEIGHT))
        .style(theme::surface::highest)
        .into()
}

fn window_button<'a>(
    svg_bytes: &'static [u8],
    message: Message,
    destructive: bool,
) -> Element<'a, Message> {
    button(icon(svg_bytes, ICON_SIZE, theme::color::muted))
        .width(Length::Fixed(BUTTON_SIZE))
        .height(Length::Fill)
        .padding(0)
        .on_press(message)
        .style(theme::button_style::icon(destructive))
        .into()
}
