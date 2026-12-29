use super::*;
use iced::widget::column;

pub(super) fn medium() -> iced::Font {
    iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }
}

pub(super) fn text_color(color: Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_t: &Theme| iced::widget::text::Style { color: Some(color) }
}

pub(super) fn chip<'a>(label: impl Into<String>, role: theme::Role, tokens: Tokens) -> Element<'a, Message> {
    let style = theme::chip_style(role, tokens);
    container(text(label.into()).size(11).font(medium()))
        .height(Length::Fixed(22.0))
        .padding([0, 8])
        .align_y(Alignment::Center)
        .style(move |t: &Theme| style(t))
        .into()
}

pub(super) fn loading<'a>(label: &'static str, tokens: Tokens) -> Element<'a, Message> {
    container(
        row![
            Spinner::new(20.0, tokens.primary()).view(),
            text(label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(36.0, 0.0, 36.0, 0.0))
    .align_x(Alignment::Center)
    .into()
}

pub(super) fn empty_note<'a>(message: &str, tokens: Tokens) -> Element<'a, Message> {
    let icon_color = tokens.primary();
    container(
        column![
            icon(icons::STORE, 30.0, move |_t| icon_color),
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(38.0, 20.0, 38.0, 20.0))
    .align_x(Alignment::Center)
    .style(theme::surface::card)
    .into()
}

pub(super) fn error_box<'a>(message: &str, action: &'static str, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    let retry = AnimatedButton::new(text(action).size(13))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(on_press)
        .style(theme::button_style::tonal(tokens));
    container(
        column![
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ERROR))
                .width(Length::Fill),
            container(retry).width(Length::Fill).align_x(Alignment::End),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(16.0, 18.0, 16.0, 18.0))
    .style(theme::surface::card)
    .into()
}
