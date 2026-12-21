//! The top-level `iced::application` program: owns the window id (needed
//! to turn the custom title bar's intents into real `window::drag` /
//! `window::toggle_maximize` / `window::close` tasks), which of the three
//! post-login screens is showing, and the one piece of state that
//! survives a screen switch - the signed-in [`Account`] and the library
//! itself, both of which the nav rail's three destinations all read from.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Length, Subscription, Task};

use crate::data::model::Account;
use crate::icons::{self, icon};
use crate::screens::settings::SpeedLimit;
use crate::screens::{downloads, library, login, settings};
use crate::theme::{self, Accent, Tokens};
use crate::token_store::{self, CachedSession};
use crate::widgets::avatar::{self, Presence};
use crate::widgets::title_bar;
use steam_auth::StoredLogin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDestination {
    Library,
    Downloads,
    Settings,
}

impl NavDestination {
    const ALL: [NavDestination; 3] = [NavDestination::Library, NavDestination::Downloads, NavDestination::Settings];

    fn label(self) -> &'static str {
        match self {
            NavDestination::Library => "Bibliotheek",
            NavDestination::Downloads => "Downloads",
            NavDestination::Settings => "Instellingen",
        }
    }

    fn icon(self) -> &'static [u8] {
        match self {
            NavDestination::Library => icons::LIBRARY,
            NavDestination::Downloads => icons::DOWNLOADS,
            NavDestination::Settings => icons::SETTINGS,
        }
    }
}

enum Screen {
    /// No window id yet - the very first frame, before `window::oldest()`
    /// resolves. Drawn as an empty base surface so there's never a flash
    /// of unstyled content.
    Booting,
    // Boxed: `login::State` carries several `String` fields and a cached
    // session, making it much larger than the other variants - boxing
    // keeps every `Screen` the size of the one active variant instead of
    // the largest.
    Login(Box<login::State>),
    Main { nav: NavDestination },
}

pub struct App {
    window_id: Option<iced::window::Id>,
    maximized: bool,
    screen: Screen,
    library: library::State,
    account: Option<Account>,
    remember_me: bool,
    /// `None` until [`Message::SavedSessionLoaded`] arrives; `Some(None)`
    /// once it has, meaning "checked, nothing cached". Kept separate from
    /// `window_id` so `Booting` -> `Login` only happens once *both*
    /// boot tasks (capturing the window id, reading the disk cache) have
    /// reported back, in whichever order they finish.
    pending_saved_session: Option<Option<CachedSession>>,
    /// The Settings screen's "Weergave" accent pick - repaints the whole
    /// app, not just that screen, which is exactly why it lives up here
    /// rather than inside `settings`'s own (stateless) view module.
    accent: Accent,
    speed_limit: SpeedLimit,
    install_dir: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    WindowOpened(iced::window::Id),
    SavedSessionLoaded(Option<CachedSession>),
    TitleBar(title_bar::Message),
    NavSelected(NavDestination),
    Login(login::Message),
    Library(library::Message),
    Downloads(downloads::Message),
    Settings(settings::Message),
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let app = Self {
            window_id: None,
            maximized: false,
            screen: Screen::Booting,
            library: library::State::default(),
            account: None,
            remember_me: false,
            pending_saved_session: None,
            accent: Accent::default(),
            speed_limit: SpeedLimit::Unlimited,
            install_dir: "C:/RustySteam/steamapps/common/Hollow Knight/Downloads/Games".to_string(),
        };

        let capture_window_id = iced::window::oldest().map(|id| {
            Message::WindowOpened(id.expect("the application's own main window should already be open"))
        });
        let load_session = Task::perform(load_saved_session(), Message::SavedSessionLoaded);

        (app, Task::batch([capture_window_id, load_session]))
    }

    pub fn title(&self) -> String {
        "RustySteam".to_string()
    }

    pub fn theme(&self) -> iced::Theme {
        theme::theme()
    }

    fn tokens(&self) -> Tokens {
        Tokens { accent: self.accent }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                self.window_id = Some(id);
                if matches!(self.screen, Screen::Booting) {
                    // Only move past Booting once we also know whether a
                    // saved session exists - see SavedSessionLoaded, which
                    // may arrive before or after this message.
                    self.enter_login_if_ready();
                }
                Task::none()
            }
            Message::SavedSessionLoaded(saved) => {
                self.pending_saved_session = Some(saved);
                self.enter_login_if_ready();
                Task::none()
            }
            Message::TitleBar(msg) => self.handle_title_bar(msg),
            Message::NavSelected(dest) => {
                if let Screen::Main { nav } = &mut self.screen {
                    *nav = dest;
                }
                Task::none()
            }
            Message::Login(msg) => self.handle_login(msg),
            Message::Library(msg) => self.library.update(msg).map(Message::Library),
            Message::Downloads(msg) => self.handle_downloads(msg),
            Message::Settings(msg) => self.handle_settings(msg),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let tokens = self.tokens();
        let subtitle = match &self.screen {
            Screen::Booting | Screen::Login(_) => None,
            Screen::Main { nav } => Some(nav.label()),
        };

        let bar = title_bar::title_bar(subtitle, self.maximized, tokens).map(Message::TitleBar);

        let body: Element<'_, Message> = match &self.screen {
            Screen::Booting => container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
                .into(),
            Screen::Login(state) => state.view(tokens).map(Message::Login),
            Screen::Main { nav } => row![self.nav_rail(*nav, tokens), self.main_content(*nav, tokens)].height(Length::Fill).into(),
        };

        container(column![bar, body].height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::surface::base)
            .into()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        match &self.screen {
            Screen::Main { .. } => {
                let ticks = self.library.subscription().map(Message::Library);
                if self.library.wants_frame_ticks() {
                    // Keeps the animated wave-progress canvases (library
                    // detail panel, downloads cards) redrawing smoothly
                    // between the slower `InstallTick`s that actually move
                    // the underlying fraction - see `widgets::wave_progress`.
                    Subscription::batch([ticks, iced::window::frames().map(|_| Message::Library(library::Message::FrameTick))])
                } else {
                    ticks
                }
            }
            Screen::Login(state) if state.is_busy() => {
                iced::window::frames().map(|_| Message::TitleBar(title_bar::Message::Noop))
            }
            _ => Subscription::none(),
        }
    }

    // -- internals -----------------------------------------------------

    fn enter_login_if_ready(&mut self) {
        if self.window_id.is_none() {
            return;
        }
        let Some(saved) = self.pending_saved_session.take() else {
            return;
        };
        if matches!(self.screen, Screen::Booting) {
            self.remember_me = saved.is_some();
            self.screen = Screen::Login(Box::new(login::State::new(saved)));
        }
    }

    fn handle_title_bar(&mut self, msg: title_bar::Message) -> Task<Message> {
        let Some(id) = self.window_id else {
            return Task::none();
        };
        match msg {
            title_bar::Message::DragStart => iced::window::drag(id),
            title_bar::Message::Minimize => iced::window::minimize(id, true),
            title_bar::Message::ToggleMaximize => {
                self.maximized = !self.maximized;
                iced::window::toggle_maximize(id)
            }
            title_bar::Message::Close => iced::window::close(id),
            title_bar::Message::Noop => Task::none(),
        }
    }

    fn handle_login(&mut self, msg: login::Message) -> Task<Message> {
        // The one piece of disk I/O this screen can trigger without
        // finishing a login: dropping the cached session so the next
        // boot doesn't show the "welcome back" card again. Handled here,
        // not inside `login::State`, so every disk write/clear this app
        // does lives in one place (see also the `LoggedIn`/`SignOut`
        // branches below and in `handle_settings`).
        if matches!(msg, login::Message::UseDifferentAccount) {
            let _ = token_store::clear();
        }

        let Screen::Login(state) = &mut self.screen else {
            return Task::none();
        };
        let (task, outcome) = state.update(msg);
        if let login::Outcome::LoggedIn { account, remember } = outcome {
            self.remember_me = remember;
            if remember {
                let session = CachedSession {
                    login: StoredLogin {
                        account_name: account.persona_name.clone(),
                        steam_id: account.steam_id,
                        refresh_token: "mock-refresh-token".to_string(),
                        guard_data: None,
                        saved_at: 0,
                    },
                    persona_name: account.persona_name.clone(),
                };
                // Best-effort, same as every other local-state write in
                // this app - a failed cache write just means the next
                // launch asks to log in again, nothing is lost.
                let _ = token_store::save(&session);
            } else {
                let _ = token_store::clear();
            }
            self.account = Some(account);
            self.screen = Screen::Main {
                nav: NavDestination::Library,
            };
        }
        task.map(Message::Login)
    }

    fn handle_downloads(&mut self, msg: downloads::Message) -> Task<Message> {
        match msg {
            downloads::Message::PauseResumeToggled(id) => {
                self.library.toggle_pause(id);
                Task::none()
            }
            downloads::Message::CancelRequested(id) => {
                self.library.cancel(id);
                Task::none()
            }
            downloads::Message::UpdateRequested(id) => self
                .library
                .update(library::Message::UpdateRequested(id))
                .map(Message::Library),
            downloads::Message::PauseAllToggled => {
                self.library.toggle_pause_all();
                Task::none()
            }
        }
    }

    fn handle_settings(&mut self, msg: settings::Message) -> Task<Message> {
        match msg {
            settings::Message::RememberMeToggled(v) => {
                self.remember_me = v;
                if !v {
                    let _ = token_store::clear();
                }
                Task::none()
            }
            settings::Message::SignOutRequested => {
                let _ = token_store::clear();
                self.account = None;
                self.remember_me = false;
                self.screen = Screen::Login(Box::new(login::State::new(None)));
                Task::none()
            }
            settings::Message::AccentChanged(accent) => {
                self.accent = accent;
                Task::none()
            }
            settings::Message::SpeedLimitChanged(limit) => {
                self.speed_limit = limit;
                Task::none()
            }
        }
    }

    fn nav_rail(&self, selected: NavDestination, tokens: Tokens) -> Element<'_, Message> {
        let item = |dest: NavDestination| {
            let active = dest == selected;
            button(
                row![icon(dest.icon(), 18.0, move |_t| if active { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT }), text(dest.label()).size(13)]
                    .spacing(12)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([10, 16])
            .on_press(Message::NavSelected(dest))
            .style(theme::button_style::nav_rail(active, tokens))
        };

        let user_chip: Element<'_, Message> = if let Some(account) = &self.account {
            row![
                avatar::avatar(&account.initial(), 36.0, Presence::Online, tokens),
                column![
                    text(account.persona_name.clone()).size(13),
                    text("Online").size(11).style(|t: &iced::Theme| iced::widget::text::Style {
                        color: Some(theme::color::muted(t))
                    }),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        } else {
            theme::space(Length::Shrink, Length::Shrink).into()
        };

        container(
            column![
                column(NavDestination::ALL.map(|d| item(d).into())).spacing(4),
                theme::space(Length::Shrink, Length::Fill),
                container(user_chip).padding(12).width(Length::Fill).style(theme::surface::row),
            ]
            .spacing(10)
            .padding(12),
        )
        .width(Length::Fixed(236.0))
        .height(Length::Fill)
        .style(theme::surface::low)
        .into()
    }

    fn main_content(&self, nav: NavDestination, tokens: Tokens) -> Element<'_, Message> {
        match nav {
            NavDestination::Library => self.library.view(tokens).map(Message::Library),
            NavDestination::Downloads => {
                downloads::view(self.library.games(), self.library.paused_progress(), tokens).map(Message::Downloads)
            }
            NavDestination::Settings => {
                let Some(account) = &self.account else {
                    return container(theme::space(Length::Fill, Length::Fill))
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into();
                };
                settings::view(account, self.remember_me, self.accent, self.speed_limit, &self.install_dir, tokens)
                    .map(Message::Settings)
            }
        }
    }
}

async fn load_saved_session() -> Option<CachedSession> {
    tokio::task::spawn_blocking(|| token_store::load().ok().flatten())
        .await
        .unwrap_or(None)
}
