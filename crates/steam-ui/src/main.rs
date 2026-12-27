//! RustySteam's native UI shell (phase 6, UI-only pass): a frameless,
//! custom-chrome window drawn entirely in Iced, following Material
//! Design 3's dark color-role system (see `theme.rs`) - "Steam, but in a
//! near-black Google jasje", per the brief.
//!
//! Every screen talks to `steam-backend` through the bridge in `backend`:
//! the UI sends commands and receives updates, so no screen calls a Steam
//! crate directly. The backend runs every real Steam call: connection and
//! sign-in, the library, installs, launching and sign-out.

// The UI is a GUI (Iced window, tray). Without this, the Windows exe would
// open a black console window when started from Explorer or the installer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod data;
mod icons;
mod logging;
mod motion;
mod qr;
mod screens;
mod screenshots;
mod theme;
mod tray;
mod update;
mod widgets;

use iced::window;
use iced::Size;

use app::App;

pub fn main() -> iced::Result {
    // Write a crash report to the log file before the window starts.
    logging::init();
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1320.0, 800.0),
            min_size: Some(Size::new(1040.0, 600.0)),
            decorations: false,
            // Close requests go through the app so it can hide to the tray.
            exit_on_close_request: false,
            icon: window::icon::from_rgba(include_bytes!("../assets/tray.rgba").to_vec(), 64, 64).ok(),
            ..window::Settings::default()
        })
        .centered()
        .run()
}
