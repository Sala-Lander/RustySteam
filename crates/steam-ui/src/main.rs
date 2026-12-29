#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod data;
mod diagnostics;
mod icons;
mod logging;
mod motion;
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

    logging::init();
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1320.0, 800.0),
            min_size: Some(Size::new(1040.0, 600.0)),
            decorations: false,

            exit_on_close_request: false,
            icon: window::icon::from_rgba(include_bytes!("../assets/tray.rgba").to_vec(), 64, 64).ok(),
            ..window::Settings::default()
        })
        .centered()
        .run()
}
