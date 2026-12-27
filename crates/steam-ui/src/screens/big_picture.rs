//! Big Picture menu mode: a full-screen, large-tile library view meant for
//! couch/TV-distance use, driven by a D-pad/arrow-key focus model instead
//! of mouse hover. It reads the same [`library::State`] the desktop
//! Library screen already has - no separate backend path, no new
//! Command/Event.
//!
//! The in-game overlay (Shift+Tab-style window compositing over another
//! process's fullscreen D3D/Vulkan surface) is a separate, much harder
//! feature and is explicitly out of scope here: this is the menu-mode
//! shell only. `app.rs` owns turning focus-left/right into an index
//! change, Accept into `primary_action`, and Back/Menu into leaving this
//! screen - this module only draws the shelf and tracks which tile has
//! focus.

use iced::widget::{column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use crate::data::model::Game;
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::game_tile;

/// A virtual UI action: the same code path drives a gamepad D-pad and the
/// arrow keys (and, later, any other input device) - nothing downstream
/// cares which one produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    Menu,
}

#[derive(Debug, Clone)]
pub enum Message {
    Action(UiAction),
    /// A tile was clicked directly - the mouse/touch fallback for the
    /// focus model (the keyboard/gamepad path must keep working without it).
    Focus(usize),
}

/// Which library tile has focus. A single row for now: `Up`/`Down` are
/// reserved for a second row (Store, Recently played) later and are
/// no-ops until then.
pub struct State {
    selected: usize,
}

impl State {
    pub fn new() -> Self {
        Self { selected: 0 }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Keeps the focus index in range after the library list changes size
    /// (a game finished installing and the list reordered, say).
    pub fn clamp(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    pub fn focus(&mut self, index: usize, len: usize) {
        if len > 0 {
            self.selected = index.min(len - 1);
        }
    }

    /// Moves focus left/right with wrap-around. Up/Down/Accept/Back/Menu
    /// are handled by `app.rs` instead (they leave this screen or launch a
    /// game, not move focus).
    pub fn mov(&mut self, action: UiAction, len: usize) {
        if len == 0 {
            return;
        }
        match action {
            UiAction::Left => self.selected = (self.selected + len - 1) % len,
            UiAction::Right => self.selected = (self.selected + 1) % len,
            _ => {}
        }
    }
}

const TILE_W: f32 = 230.0;
const COVER_H: f32 = 260.0;

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let games = library.games();
    let tiles: Vec<Element<'_, Message>> = games
        .iter()
        .enumerate()
        .map(|(index, game)| tile(game, library, index, index == state.selected(), tokens))
        .collect();

    let hint = row![
        hint_pill("Enter / A", "Play"),
        hint_pill("Esc / B", "Back"),
        hint_pill("Start", "Exit Big Picture"),
    ]
    .spacing(24);

    let header = row![
        text("Big Picture")
            .size(26)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
        theme::space(Length::Fill, Length::Shrink),
        hint,
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let shelf_label = text("Library").size(18).style(|_t: &Theme| iced::widget::text::Style {
        color: Some(theme::ON_SURFACE_VARIANT),
    });

    let shelf: Element<'_, Message> = if tiles.is_empty() {
        container(text("No games yet.").size(14))
            .padding(40)
            .into()
    } else {
        scrollable(row(tiles).spacing(18).padding(theme::padding4(4.0, 4.0, 24.0, 4.0)))
            .horizontal()
            .width(Length::Fill)
            .into()
    };

    container(
        column![header, theme::space(Length::Fill, Length::Fixed(28.0)), shelf_label, shelf]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .padding(theme::padding4(36.0, 48.0, 36.0, 48.0))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::surface::base)
    .into()
}

fn tile<'a>(game: &'a Game, library: &'a library::State, index: usize, focused: bool, tokens: Tokens) -> Element<'a, Message> {
    let cover = game_tile::cover::<Message>(library.art(), game, TILE_W, COVER_H);
    let name = text(game.name.as_str())
        .size(15)
        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT });
    let status = text(game_tile::status_label(&game.status))
        .size(12)
        .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ON_SURFACE_VARIANT) });

    let body = column![cover, name, status].spacing(6).width(Length::Fixed(TILE_W));

    let border = Border {
        color: if focused { tokens.primary() } else { Color::TRANSPARENT },
        width: 3.0,
        radius: 14.0.into(),
    };
    let background = if focused { theme::SURFACE_HIGH } else { theme::SURFACE_CONTAINER };
    let card = container(body).padding(10).style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(background)),
        border,
        ..container::Style::default()
    });
    mouse_area(card).on_press(Message::Focus(index)).into()
}

fn hint_pill<'a>(key: &'a str, label: &'a str) -> Element<'a, Message> {
    row![
        text(key).size(12).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
        text(label).size(12).style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ON_SURFACE_VARIANT) }),
    ]
    .spacing(6)
    .into()
}
