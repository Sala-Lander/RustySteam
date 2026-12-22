//! The custom, OS-chrome-free title bar (`decorations = false`).
//!
//! Only draws the bar and reports intent ([`Message`]); `app.rs` owns the
//! window id and turns each message into the matching `iced::window` task.
//! Window buttons are animated ([`AnimatedButton`]): a soft state-layer
//! tint fades in on hover (fast effects spring) and the close button blends
//! to Windows red.

use iced::widget::{container, mouse_area, row, text};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::m3button::AnimatedButton;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    DragStart,
    Minimize,
    ToggleMaximize,
    Close,
}

const BAR_HEIGHT: f32 = 44.0;
const ICON_SIZE: f32 = 15.0;
const BUTTON_SIZE: f32 = 46.0;

pub fn title_bar<'a>(subtitle: Option<&str>, maximized: bool, tokens: Tokens) -> Element<'a, Message> {
    let mark = container(
        text("R")
            .size(13)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(theme::hex(0x0b0b0e)) }),
    )
    .width(Length::Fixed(24.0))
    .height(Length::Fixed(24.0))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(move |_t: &Theme| container::Style {
        background: Some(brand_gradient(tokens)),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    });

    let brand = row![
        mark,
        text("RustySteam")
            .size(13)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
    ]
    .spacing(9)
    .align_y(Alignment::Center);

    let brand: Element<'_, Message> = match subtitle {
        Some(s) if !s.is_empty() => row![
            brand,
            text("/")
                .size(13)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            text(s.to_string()).size(13).style(|t: &Theme| iced::widget::text::Style {
                color: Some(theme::color::muted(t))
            }),
        ]
        .spacing(9)
        .align_y(Alignment::Center)
        .into(),
        _ => brand.into(),
    };

    // The empty middle strip drags the window.
    let drag_region = mouse_area(
        container(theme::space(Length::Fill, Length::Fill))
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
        container(brand).padding([0, 12]).align_y(Alignment::Center).height(Length::Fill),
        drag_region,
        controls,
    ]
    .align_y(Alignment::Center)
    .height(Length::Fixed(BAR_HEIGHT));

    container(content)
        .width(Length::Fill)
        .height(Length::Fixed(BAR_HEIGHT))
        .style(theme::surface::low)
        .into()
}

fn brand_gradient(tokens: Tokens) -> Background {
    use iced::gradient::Linear;
    use iced::Radians;
    Background::Gradient(iced::Gradient::Linear(
        Linear::new(Radians(std::f32::consts::FRAC_PI_4))
            .add_stop(0.0, tokens.primary())
            .add_stop(1.0, tokens.tertiary()),
    ))
}

fn window_button<'a>(svg_bytes: &'static [u8], message: Message, destructive: bool) -> Element<'a, Message> {
    let mut button = AnimatedButton::new(icon(svg_bytes, ICON_SIZE, theme::color::muted))
        .width(Length::Fixed(BUTTON_SIZE))
        .height(Length::Fixed(BAR_HEIGHT))
        .padding(0)
        .clip_radius(0.0)
        .on_press(message)
        .style(theme::button_style::icon);
    if destructive {
        button = button.hover_fill(theme::CLOSE_HOVER, iced::Color::WHITE);
    }
    button.into()
}
