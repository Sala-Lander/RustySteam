//! The settings screen: account info, the "remember me" switch (mirrors
//! [`crate::token_store`]/the login screen's checkbox, so turning it off
//! here also clears the cached session immediately rather than waiting
//! for the next login), the accent-color switcher that repaints the whole
//! app live, the install location + a (cosmetic, this phase has no real
//! bandwidth throttle yet) download speed-limit picker, and an "about"
//! card.

use iced::widget::{button, column, container, row, stack, text, text_input, toggler};
use iced::{Alignment, Element, Length};

use crate::data::model::Account;
use crate::icons::{self, icon};
use crate::theme::{self, Accent, Tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedLimit {
    Unlimited,
    Mb10,
    Mb5,
}

impl SpeedLimit {
    pub const ALL: [SpeedLimit; 3] = [SpeedLimit::Unlimited, SpeedLimit::Mb10, SpeedLimit::Mb5];

    fn label(self) -> &'static str {
        match self {
            SpeedLimit::Unlimited => "Onbeperkt",
            SpeedLimit::Mb10 => "10 MB/s",
            SpeedLimit::Mb5 => "5 MB/s",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    RememberMeToggled(bool),
    SignOutRequested,
    AccentChanged(Accent),
    SpeedLimitChanged(SpeedLimit),
}

fn card<'a>(title: &'a str, content: Element<'a, Message>) -> Element<'a, Message> {
    container(
        column![
            text(title).size(14).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
            content,
        ]
        .spacing(14),
    )
    .padding(20)
    .width(Length::Fixed(620.0))
    .style(theme::surface::card)
    .into()
}

fn row_label<'a>(title: &'a str, subtitle: Option<&'a str>) -> Element<'a, Message> {
    let mut col = column![text(title).size(14)].spacing(3);
    if let Some(s) = subtitle {
        col = col.push(text(s).size(11).style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }));
    }
    col.into()
}

pub fn view<'a>(
    account: &'a Account,
    remember_me: bool,
    accent: Accent,
    speed_limit: SpeedLimit,
    install_dir: &'a str,
    tokens: Tokens,
) -> Element<'a, Message> {
    let header = row![
        icon(icons::SETTINGS, 20.0, move |_t| tokens.primary()),
        text("Instellingen").size(22).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let account_card = card(
        "Account",
        row![
            crate::widgets::avatar::avatar(&account.initial(), 48.0, crate::widgets::avatar::Presence::Online, tokens),
            column![
                text(account.persona_name.clone()).size(15).font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                }),
                text(format!("SteamID: {}", account.steam_id)).size(12).style(|t: &iced::Theme| {
                    iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                }),
            ]
            .spacing(3),
            theme::space(Length::Fill, Length::Shrink),
            button(
                row![icon(icons::LOGOUT, 14.0, move |_t| tokens.on_secondary_container()), text("Afmelden")]
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .padding([10, 16])
            .on_press(Message::SignOutRequested)
            .style(theme::button_style::tonal(tokens)),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .into(),
    );

    let session_card = card(
        "Sessie",
        column![
            row![
                row_label("Sessie onthouden", Some("Het token wordt versleuteld opgeslagen met Windows DPAPI.")),
                theme::space(Length::Fill, Length::Shrink),
                toggler(remember_me).on_toggle(Message::RememberMeToggled).size(22).style(theme::switch_style(tokens)),
            ]
            .align_y(Alignment::Center),
        ]
        .into(),
    );

    let accent_card = card(
        "Weergave",
        column![
            row_label("Accentkleur", Some("Kleurt knoppen, selecties en de voortgangsbalk.")),
            row(Accent::ALL.map(|a| accent_swatch(a, a == accent).into())).spacing(14),
        ]
        .spacing(12)
        .into(),
    );

    let downloads_card = card(
        "Downloads",
        column![
            column![
                row_label("Installatiemap", None),
                row![
                    text_input("", install_dir).padding(10).style(theme::input_style::readonly),
                    button(text("Wijzigen").size(13)).padding([10, 16]).style(theme::button_style::tonal(tokens)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(8),
            column![
                row_label("Snelheidslimiet", Some("Beperkt de downloadsnelheid.")),
                row(SpeedLimit::ALL.iter().enumerate().map(|(i, &s)| {
                    let pos = match i {
                        0 => theme::button_style::SegPos::First,
                        i if i == SpeedLimit::ALL.len() - 1 => theme::button_style::SegPos::Last,
                        _ => theme::button_style::SegPos::Middle,
                    };
                    button(text(s.label()).size(12))
                        .padding([8, 14])
                        .on_press(Message::SpeedLimitChanged(s))
                        .style(theme::button_style::segmented(pos, s == speed_limit, tokens))
                        .into()
                }))
                .spacing(0),
            ]
            .spacing(8),
        ]
        .spacing(18)
        .into(),
    );

    let about_card = card(
        "Over",
        column![
            row![row_label("Versie", None), theme::space(Length::Fill, Length::Shrink), text("0.1.0 (UI-schil)").size(13)]
                .align_y(Alignment::Center),
            row![
                row_label("Broncode", None),
                theme::space(Length::Fill, Length::Shrink),
                text("github.com/Sala-Lander/RustySteam").size(12).style(|t: &iced::Theme| {
                    iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                }),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .into(),
    );

    container(
        iced::widget::scrollable(
            column![header, account_card, session_card, accent_card, downloads_card, about_card].spacing(16),
        )
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(32)
    .style(theme::surface::base)
    .into()
}

fn accent_swatch<'a>(accent: Accent, selected: bool) -> Element<'a, Message> {
    let swatch_tokens = Tokens { accent };
    let color = swatch_tokens.primary();
    // The swatch's own "ink" - the reference draws the selected
    // checkmark in that accent's `--on-primary`, not the app's current
    // accent, since the swatch always shows its *own* colors.
    let ink = swatch_tokens.on_primary();

    let dot = container(theme::space(Length::Fixed(34.0), Length::Fixed(34.0)))
        .style(move |_t: &iced::Theme| iced::widget::container::Style {
            background: Some(iced::Background::Color(color)),
            border: iced::Border { radius: 17.0.into(), ..iced::Border::default() },
            ..iced::widget::container::Style::default()
        });

    let swatch: Element<'_, Message> = if selected {
        stack![
            dot,
            container(icon(icons::CHECK, 16.0, move |_t| ink))
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        ]
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .into()
    } else {
        dot.into()
    };

    // A two-ring halo around the selected swatch: a surface-colored gap
    // then an on-surface ring, standing off from the color circle itself
    // (the reference's selected-swatch box-shadow) rather than a border
    // drawn flush against it.
    let haloed = container(swatch).padding(4).style(move |_t: &iced::Theme| iced::widget::container::Style {
        border: iced::Border {
            color: if selected { theme::ON_SURFACE } else { iced::Color::TRANSPARENT },
            width: 2.0,
            radius: 23.0.into(),
        },
        ..iced::widget::container::Style::default()
    });

    button(column![haloed, text(accent.label()).size(10)].spacing(6).align_x(Alignment::Center))
        .padding(4)
        .on_press(Message::AccentChanged(accent))
        .style(|_t: &iced::Theme, _s| iced::widget::button::Style::default())
        .into()
}
