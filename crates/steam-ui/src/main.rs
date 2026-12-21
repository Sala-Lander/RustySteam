//! RustySteam's native UI shell (phase 6, UI-only pass): a frameless,
//! custom-chrome window drawn entirely in Iced, following Material
//! Design 3's dark color-role system (`Theme::custom` + the `Extended`
//! palette, see `theme.rs`) - "Steam, but in a near-black Google jasje",
//! per the brief.
//!
//! This phase wires up every screen (login, library, downloads, settings)
//! against the mock data in `data::mock` rather than the real
//! steam-session/steam-content/steam-install/steam-launch crates - see
//! `data/mock.rs`'s and `screens/library.rs`'s doc comments for exactly
//! where that seam is, so the next phase swaps data sources in rather
//! than rewriting screens.

#![allow(dead_code)]

mod app;
mod data;
mod icons;
mod motion;
mod screens;
mod theme;
mod token_store;
mod widgets;

use iced::window;
use iced::Size;

use app::App;

pub fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1320.0, 800.0),
            min_size: Some(Size::new(1040.0, 600.0)),
            decorations: false,
            ..window::Settings::default()
        })
        .centered()
        .run()
}
