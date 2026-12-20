//! A first, small settings screen: the account info the title bar/library
//! already show, the "remember me" toggle (mirrors
//! [`crate::token_store`]/the login screen's checkbox, so turning it off
//! here also clears the cached session immediately rather than waiting
//! for the next login), and the install location placeholder every
//! library client has.
//!
//! Everything else a real Steam client's settings has (downloads
//! bandwidth caps, per-game launch options, interface language, ...) is
//! out of scope for this first UI pass - this screen exists to prove the
//! nav rail's third destination and to host the sign-out action, not to
//! be feature-complete yet.

use iced::widget::{button, checkbox, column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::data::model::Account;
use crate::icons::{self, icon};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    RememberMeToggled(bool),
    SignOutRequested,
}

fn section<'a>(title: &'a str, content: Element<'a, Message>) -> Element<'a, Message> {
    container(
        column![
            text(title).size(13).style(|t: &iced::Theme| iced::widget::text::Style {
                color: Some(theme::color::muted(t))
            }),
            content,
        ]
        .spacing(10),
    )
    .padding(18)
    .width(Length::Fixed(520.0))
    .style(theme::surface::raised)
    .into()
}

pub fn view<'a>(account: &'a Account, remember_me: bool) -> Element<'a, Message> {
    let header = row![icon(icons::SETTINGS, 20.0, theme::color::primary), text("Instellingen").size(22)]
        .spacing(10)
        .align_y(Alignment::Center);

    let account_section = section(
        "Account",
        row![
            icon(icons::USER, 28.0, theme::color::primary),
            column![
                text(account.persona_name.clone()).size(15),
                text(format!("SteamID: {}", account.steam_id)).size(12).style(|t: &iced::Theme| {
                    iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                }),
            ]
            .spacing(2),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
    );

    let session_section = section(
        "Sessie",
        column![
            checkbox(remember_me)
                .label("Onthoud mij op deze computer")
                .on_toggle(Message::RememberMeToggled)
                .style(theme::checkbox_style),
            button(row![icon(icons::LOGOUT, 14.0, theme::color::danger), text("Uitloggen")].spacing(8).align_y(Alignment::Center))
                .padding([8, 14])
                .on_press(Message::SignOutRequested)
                .style(theme::button_style::danger),
        ]
        .spacing(12)
        .into(),
    );

    let storage_section = section(
        "Opslag",
        row![
            icon(icons::FOLDER, 18.0, theme::color::muted),
            text("C:/RustySteam/steamapps").size(13),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    );

    container(
        column![header, account_section, session_section, storage_section]
            .spacing(16),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(32)
    .style(theme::surface::base)
    .into()
}
