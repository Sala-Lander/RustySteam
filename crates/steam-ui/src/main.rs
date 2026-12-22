//! RustySteam's native UI shell (phase 6, UI-only pass): a frameless,
//! custom-chrome window drawn entirely in Iced, following Material
//! Design 3's dark color-role system (see `theme.rs`) - "Steam, but in a
//! near-black Google jasje", per the brief.
//!
//! Every screen talks to `steam-backend` through the bridge in `backend`:
//! the UI sends commands and receives updates, so no screen calls a Steam
//! crate directly. The backend opens a real connection to Steam at startup;
//! the sign-in flow and the demo library are placeholders that the next
//! blocks replace with the real Steam calls, with the UI staying as it is.

#![allow(dead_code)]

mod app;
mod backend;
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
