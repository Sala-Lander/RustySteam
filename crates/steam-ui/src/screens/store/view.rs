use iced::widget::{column, container, grid, image, mouse_area, responsive, row, scrollable, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use crate::data::model::{
    AppId, StoreBrowseBy, StoreGameDetails, StoreListing, StoreMovie, StorePrice, StoreReview, StoreReviewSummary, StoreScreenshot,
    STORE_CATEGORIES, STORE_GENRES, STORE_TAGS,
};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

use super::*;

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let subtitle = match (&state.view, state.wishlist_only) {
        (View::Detail, _) => state
            .detail
            .as_ref()
            .map(|detail| detail.name.clone())
            .unwrap_or_else(|| "Game page".to_string()),
        (View::Browse, true) => "Your Steam wishlist".to_string(),
        (View::Browse, false) => "Search and browse Steam".to_string(),
    };

    let wishlist_active = state.view == View::Browse && state.wishlist_only;
    let wishlist_color = if wishlist_active { tokens.primary() } else { theme::ON_SURFACE_VARIANT };
    let wishlist_btn = AnimatedButton::new(icon(
        if wishlist_active { icons::HEART_FILLED } else { icons::HEART },
        20.0,
        move |_t: &Theme| wishlist_color,
    ))
    .width(Length::Fixed(40.0))
    .height(Length::Fixed(40.0))
    .padding(0)
    .clip_radius(theme::PILL)
    .on_press(Message::OpenWishlist)
    .style(theme::button_style::icon);
    let activate_btn = AnimatedButton::new(
        row![
            icon(icons::STORE, 16.0, move |_t| tokens.on_secondary_container()),
            text("Activate a Product").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(9.0, 16.0, 9.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::ActivateOpen)
    .style(theme::button_style::tonal(tokens));

    let title_col = column![
        text("Store").size(28).font(medium()),
        text(subtitle).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(2)
    .width(Length::Shrink);
    let search_slot = container(container(search_field(state, tokens)).width(Length::Fill).max_width(520.0))
        .width(Length::Fill)
        .align_x(Alignment::Center);
    let header = container(
        row![
            title_col,
            search_slot,
            row![wishlist_btn, activate_btn].spacing(8).align_y(Alignment::Center),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(20.0, 28.0, 12.0, 28.0));

    let body: Element<'a, Message> = if state.view == View::Detail {
        detail_view(state, library, tokens)
    } else {
        browse_view(state, library, tokens)
    };
    let scroll = scrollable(
        container(container(body).width(Length::Fill).max_width(1700.0))
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 38.0, 32.0, 28.0))
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    let base: Element<'a, Message> = column![header, scroll].width(Length::Fill).height(Length::Fill).into();
    if !state.activate_open {
        return base;
    }
    let dialog = container(activate_dialog(state, tokens))
        .width(Length::Fixed(440.0))
        .padding(26)
        .style(theme::surface::dialog);
    let dialog_layer: Element<'a, Message> = container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into();

    let scrim: Element<'a, Message> = mouse_area(
        container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(Color { a: 0.66, ..Color::BLACK })),
                ..container::Style::default()
            }),
    )
    .on_press(Message::ActivateClose)
    .on_scroll(|_| Message::ActivateClose)
    .into();
    let overlay: Element<'a, Message> = stack(vec![scrim, dialog_layer]).width(Length::Fill).height(Length::Fill).into();
    stack(vec![base, overlay]).width(Length::Fill).height(Length::Fill).into()
}

mod browse;
mod common;
mod detail;

use browse::*;
use common::*;
use detail::*;
