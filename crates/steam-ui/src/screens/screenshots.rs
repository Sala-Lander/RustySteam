//! Screenshots screen: pick a game and look at its local screenshots
//! (RustySteam captures and the screenshots of the official Steam client).

use iced::widget::{column, container, image, row, scrollable, text};
use iced::{Alignment, ContentFit, Element, Length, Theme};

use crate::data::art::ArtCache;
use crate::data::model::{fmt_disk_bytes, AppId, Screenshot};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

#[derive(Debug, Clone)]
pub enum Message {
    /// Show the screenshots of this game.
    ChooseGame(AppId),
    /// Read the screenshot folder again.
    Refresh,
    /// Show this screenshot in the big viewer.
    Select(usize),
    /// Open the screenshot folder in the file manager.
    OpenFolder,
}

/// State of the Screenshots screen while the app runs.
pub struct State {
    /// The game whose screenshots are shown.
    pub game: Option<AppId>,
    pub items: Vec<Screenshot>,
    pub loading: bool,
    pub selected: usize,
    art: ArtCache,
}

impl State {
    pub fn new() -> Self {
        Self {
            game: None,
            items: Vec::new(),
            loading: false,
            selected: 0,
            art: ArtCache::new(),
        }
    }

    /// Switch to another game's screenshots: clear the list and drop every
    /// cached image handle (switching games is rare enough that rebuilding
    /// the cache from scratch is simpler than diffing the old list).
    pub fn choose_game(&mut self, app_id: AppId) {
        self.game = Some(app_id);
        self.items.clear();
        self.selected = 0;
        self.loading = true;
        self.art = ArtCache::new();
    }

    /// Apply the screenshot list the backend sent. Handles for screenshots
    /// that are no longer in the new list are dropped, the same way
    /// `library`/`store` forget art that scrolled out of view.
    pub fn apply(&mut self, app_id: AppId, items: Vec<Screenshot>) {
        if self.game == Some(app_id) {
            for old in &self.items {
                if !items.iter().any(|item| item.path == old.path) {
                    self.art.forget(&old.path);
                }
            }
            self.items = items;
            self.loading = false;
            if self.selected >= self.items.len() {
                self.selected = 0;
            }
        }
    }

    fn art(&self) -> &ArtCache {
        &self.art
    }
}

fn medium() -> iced::Font {
    iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }
}

fn text_color(color: iced::Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_t| iced::widget::text::Style { color: Some(color) }
}

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let subtitle = match state.game.and_then(|id| library.game(id)) {
        Some(game) => format!("{} · local screenshots", game.name),
        None => "Pick a game to see its screenshots".to_string(),
    };
    let title_col = column![
        text("Screenshots").size(24).font(medium()),
        text(subtitle).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(3)
    .width(Length::Fill);
    let mut actions: Vec<Element<'a, Message>> = Vec::new();
    if state.game.is_some() {
        actions.push(
            AnimatedButton::new(
                row![
                    icon(icons::FOLDER, 16.0, move |_t| tokens.on_secondary_container()),
                    text("Open folder").size(13),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenFolder)
            .style(theme::button_style::tonal(tokens))
            .into(),
        );
        actions.push(
            AnimatedButton::new(
                row![
                    icon(icons::SYNC, 16.0, move |_t| tokens.on_secondary_container()),
                    text("Refresh").size(13),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
            .clip_radius(theme::PILL)
            .on_press(Message::Refresh)
            .style(theme::button_style::tonal(tokens))
            .into(),
        );
    }
    let header = container(
        row![title_col, row(actions).spacing(8).align_y(Alignment::Center)]
            .spacing(14)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 12.0, 28.0));

    let body: Element<'a, Message> = if state.game.is_none() {
        let mut chips: Vec<Element<'a, Message>> = Vec::new();
        for game in library.all_games() {
            let id = game.app_id;
            chips.push(
                AnimatedButton::new(text(game.name.clone()).size(13).font(medium()))
                    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::ChooseGame(id))
                    .style(theme::button_style::tonal(tokens))
                    .into(),
            );
        }
        if chips.is_empty() {
            text("Sign in to see your games.")
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into()
        } else {
            column![
                text("Pick a game").size(17).font(medium()),
                FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into()
        }
    } else if state.loading {
        text("Loading screenshots…")
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into()
    } else if state.items.is_empty() {
        column![
            text("No screenshots yet for this game.").size(15).font(medium()),
            text("Press F12 while a game is running to save a screenshot. Screenshots of the official Steam client show up here too.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(6)
        .width(Length::Fill)
        .into()
    } else {
        let selected = state.selected.min(state.items.len() - 1);
        let shot = &state.items[selected];
        let viewer: Element<'a, Message> = container(
            image(state.art().file(&shot.path))
                .width(Length::Fill)
                .height(Length::Fixed(420.0))
                .content_fit(ContentFit::Contain)
                .border_radius(14.0),
        )
        .width(Length::Fill)
        .padding(8)
        .style(theme::surface::card)
        .into();
        let caption = format!(
            "{} · {} · {}",
            shot.file_name,
            fmt_disk_bytes(shot.size_bytes),
            if shot.source.is_empty() { "Screenshot" } else { &shot.source }
        );
        let mut thumbs: Vec<Element<'a, Message>> = Vec::new();
        for (index, item) in state.items.iter().enumerate() {
            let active = index == selected;
            let thumb = AnimatedButton::new(
                image(state.art().file(&item.path))
                    .width(Length::Fixed(148.0))
                    .height(Length::Fixed(84.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(10.0),
            )
            .padding(3)
            .clip_radius(14.0)
            .on_press(Message::Select(index))
            .style(move |_t: &Theme, status| {
                let hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(iced::Background::Color(if active {
                        theme::SURFACE_HIGH
                    } else if hovered {
                        theme::SURFACE_CONTAINER
                    } else {
                        iced::Color::TRANSPARENT
                    })),
                    border: iced::Border {
                        color: if active { tokens.primary() } else { iced::Color::TRANSPARENT },
                        width: 2.0,
                        radius: 14.0.into(),
                    },
                    shadow: if hovered {
                        iced::Shadow {
                            color: theme::with_alpha(iced::Color::BLACK, 0.35),
                            offset: iced::Vector::new(0.0, 2.0),
                            blur_radius: 8.0,
                        }
                    } else {
                        iced::Shadow::default()
                    },
                    ..iced::widget::button::Style::default()
                }
            });
            thumbs.push(thumb.into());
        }
        let game_chips: Vec<Element<'a, Message>> = library
            .all_games()
            .iter()
            .map(|game| {
                let id = game.app_id;
                let active = state.game == Some(id);
                AnimatedButton::new(text(game.name.clone()).size(12))
                    .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::ChooseGame(id))
                    .style(theme::button_style::filter_chip(active, tokens))
                    .into()
            })
            .collect();
        column![
            viewer,
            text(caption).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
            FlowRow::new(thumbs, 6.0).line_spacing(6.0).width(Length::Fill),
            text("Game").size(13).font(medium()),
            FlowRow::new(game_chips, 6.0).line_spacing(6.0).width(Length::Fill),
        ]
        .spacing(12)
        .width(Length::Fill)
        .into()
    };

    let scroll = scrollable(
        container(body).width(Length::Fill).padding(theme::padding4(8.0, 38.0, 32.0, 28.0)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);
    column![header, scroll].width(Length::Fill).height(Length::Fill).into()
}
