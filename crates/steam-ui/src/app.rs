//! Top-level `iced::application` program.
//!
//! Owns the window id (custom title bar intents), the login/main screen
//! switch with M3 fade-through transitions, the nav rail with the clickable
//! profile chip + popup menu, all dialogs (install, cancel, sign out,
//! install folder, properties, uninstall) with expand-along-y motion, and
//! the snackbar. The app asks for frames only while something is actually
//! moving (screen transitions, dialogs, login steps, downloads, launch
//! timers, snackbar); in between, buttons, switches and pop checks request
//! their own redraws, so an idle window draws nothing at all.

use std::time::{Duration, Instant};

use iced::widget::{column, container, mouse_area, progress_bar, row, scrollable, stack, text, text_input};
use iced::{Alignment, Element, Length, Subscription, Task, Theme};

use crate::backend::{self, Bridge};
use crate::data::model::{
    fmt_bytes_mb, fmt_disk_bytes, Account, AppId, Game, InstallStatus, Notification, NotificationKind, SpeedSchedule,
};
use crate::icons::{self, icon};
use crate::logging;
use crate::update;
use crate::motion::{
    self, Curve, DIALOG_IN, DIALOG_MORPH, DIALOG_OUT, SNACK_IN, SNACK_OUT, VIEW_DELAY, VIEW_IN, VIEW_NAV, VIEW_OUT,
};
use crate::screens::settings::SpeedLimit;
use crate::screens::{achievements, big_picture, cloud, downloads, friends, library, login, screenshots, settings, store, workshop};
use crate::screenshots as capture;
use crate::theme::{self, Accent, Tokens};
use crate::widgets::avatar::{self, Presence};
use crate::widgets::game_tile;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::{Morph, Pop, Reveal, Zoom};
use crate::widgets::title_bar;
use crate::tray;
use steam_backend::{Command, ConnectionState, LoginErrorKind};

pub const VIEW_TOTAL: Duration = Duration::from_millis(390);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDestination {
    Library,
    Store,
    Workshop,
    Friends,
    Screenshots,
    Downloads,
    Settings,
}

impl NavDestination {
    const ALL: [NavDestination; 7] = [
        NavDestination::Library,
        NavDestination::Store,
        NavDestination::Workshop,
        NavDestination::Friends,
        NavDestination::Screenshots,
        NavDestination::Downloads,
        NavDestination::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NavDestination::Library => "Library",
            NavDestination::Store => "Store",
            NavDestination::Workshop => "Workshop",
            NavDestination::Friends => "Friends",
            NavDestination::Screenshots => "Screenshots",
            NavDestination::Downloads => "Downloads",
            NavDestination::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static [u8] {
        match self {
            NavDestination::Library => icons::LIBRARY,
            NavDestination::Store => icons::STORE,
            NavDestination::Workshop => icons::WORKSHOP,
            NavDestination::Friends => icons::FRIENDS,
            NavDestination::Screenshots => icons::SCREENSHOT,
            NavDestination::Downloads => icons::DOWNLOADS,
            NavDestination::Settings => icons::SETTINGS,
        }
    }
}

/// Tabs of the per-game settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropsTab {
    General,
    Files,
    Cloud,
    Achievements,
}

impl PropsTab {
    const ALL: [PropsTab; 4] = [PropsTab::General, PropsTab::Files, PropsTab::Cloud, PropsTab::Achievements];

    fn label(self) -> &'static str {
        match self {
            PropsTab::General => "General",
            PropsTab::Files => "Local files",
            PropsTab::Cloud => "Cloud saves",
            PropsTab::Achievements => "Achievements",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScreenKind {
    Login,
    Main,
    /// Full-screen, large-tile library shell for couch/controller use (see
    /// `screens::big_picture`). The in-game overlay is a separate, later
    /// feature; this is the menu-mode shell only.
    BigPicture,
}

struct Transition {
    started: Instant,
}

struct ViewTransition {
    started: Instant,
}

struct ProfileState {
    opened_at: Instant,
    closing_at: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DialogKind {
    Install(AppId),
    CancelDownload(AppId),
    SignOut,
    DirEdit,
    Properties(AppId),
    Uninstall(AppId),
    AchievementConfirm,
}

struct DialogState {
    kind: DialogKind,
    opened_at: Instant,
    closing_at: Option<Instant>,
    /// Present while the dialog morphs from another kind (e.g. properties
    /// → uninstall): the old body cross-fades out while the card resizes.
    morph: Option<DialogMorph>,
}

struct DialogMorph {
    from: DialogKind,
    started: Instant,
}

#[derive(Debug, Clone, Copy)]
enum SnackAction {
    PlayCompleted(AppId),
}

struct Snack {
    message: String,
    action: Option<(String, SnackAction)>,
    shown_at: Instant,
    closing_at: Option<Instant>,
}

pub struct App {
    backend: Bridge,
    window_id: Option<iced::window::Id>,
    maximized: bool,
    booted: bool,
    screen: ScreenKind,
    transition: Option<Transition>,
    login: Option<Box<login::State>>,
    library: library::State,
    friends: friends::State,
    cloud: cloud::State,
    achievements: achievements::State,
    /// Native Steam Store screen state (browse, search, game page, wishlist).
    store: store::State,
    /// Steam Workshop screen state (browse, subscriptions, downloads).
    workshop: workshop::State,
    /// Local screenshots of a game.
    screenshots: screenshots::State,
    /// In-app notifications, newest first.
    notifications: Vec<Notification>,
    notifications_open: bool,
    notifications_opened_at: Instant,
    /// Lower speed limit during a time window.
    speed_schedule: SpeedSchedule,
    /// The game whose achievements were last requested for the library.
    ach_requested: Option<AppId>,
    /// The installed game whose Steam-library check was last requested.
    steam_link_checked: Option<AppId>,
    /// Selected tab and launch options text of the per-game settings dialog.
    props_tab: PropsTab,
    launch_input: String,
    /// Settings shown on the Settings screen (kept in settings.json).
    minimize_to_tray: bool,
    start_with_windows: bool,
    /// Developer mode: unlocks the achievement Unlock/Lock buttons.
    developer_mode: bool,
    /// True while the notification-area icon is up.
    tray_installed: bool,
    /// Set when the tray menu asked to quit (so closing is allowed).
    quitting: bool,
    account: Option<Account>,
    remember_me: bool,
    accent: Accent,
    speed_limit: SpeedLimit,
    install_dir: String,
    dir_input: String,
    nav: NavDestination,
    view_transition: Option<ViewTransition>,
    presence: Presence,
    profile: Option<ProfileState>,
    dialog: Option<DialogState>,
    snack: Option<Snack>,
    /// The game whose store details were last requested.
    details_for: Option<AppId>,
    /// The achievement change that waits for confirmation: app, internal
    /// name, display name, and the new unlocked state.
    pending_achievement: Option<(AppId, String, String, bool)>,
    /// What the app knows about a newer RustySteam release.
    update: update::State,
    /// True while the user asked for the update check (so failures show).
    update_manual: bool,
    /// Big Picture's own state: only the focused library tile (see
    /// `screens::big_picture`); the game data itself still lives in `library`.
    big_picture: big_picture::State,
    /// The first connected gamepad, polled while Big Picture is open.
    /// `None` when gilrs failed to init (no supported backend) - Big
    /// Picture still works from the keyboard in that case.
    gamepad: Option<gilrs::Gilrs>,
}

#[derive(Debug, Clone)]
pub enum Message {
    WindowOpened(iced::window::Id),
    Frame,
    // Boxed: backend events are much larger than the other messages.
    Backend(Box<backend::Event>),
    TitleBar(title_bar::Message),
    NavSelected(NavDestination),
    Login(login::Message),
    Library(library::Message),
    Friends(friends::Message),
    Cloud(cloud::Message),
    Achievements(achievements::Message),
    Store(store::Message),
    Workshop(workshop::Message),
    Screenshots(screenshots::Message),
    /// Show or hide the notification panel.
    NotificationsToggle,
    NotificationsClear(Option<u64>),
    /// Swallow clicks on the notification panel itself.
    NotificationsNoop,
    /// Check the F12 screenshot hotkey while a game runs (Windows).
    CapturePoll,
    Downloads(downloads::Message),
    Settings(settings::Message),
    /// The window was asked to close (Alt+F4, taskbar, title bar button).
    CloseRequested(iced::window::Id),
    /// Check the tray icon and its menu.
    TrayPoll,
    /// Another tab of the per-game settings dialog was clicked.
    PropsTabSelected(PropsTab),
    LaunchOptionsChanged(String),
    LaunchOptionsSave,
    /// Open a folder in the system file manager.
    OpenFolder(String),
    /// Check the files of an installed game.
    VerifyRequested(AppId),
    /// Stop a running file check; the game stays installed.
    VerifyCancel(AppId),
    // Dialogs
    DialogClose,
    DialogScrim,
    DialogNoop,
    InstallConfirm(AppId),
    CancelConfirm(AppId),
    SignOutConfirm,
    DirInputChanged(String),
    DirSave,
    UninstallAsk(AppId),
    UninstallConfirm(AppId),
    /// Confirm the pending achievement unlock/lock.
    AchievementToggleConfirm,
    /// The update check finished: a newer release, no newer release, or an error.
    UpdateChecked(Result<Option<update::UpdateInfo>, String>),
    // Profile popup
    ProfileToggle,
    SetPresence(Presence),
    ProfileSettings,
    // Snackbar
    SnackAction,
    // Big Picture
    /// Switch to the full-screen Big Picture shell (from the sidebar).
    BigPictureEnter,
    BigPicture(big_picture::Message),
    /// Timer tick: drain any pending gamepad button events.
    GamepadPoll,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let (backend, run_backend) = Bridge::start();
        let saved = steam_backend::settings::load();
        let app = Self {
            backend,
            window_id: None,
            maximized: false,
            booted: false,
            screen: ScreenKind::Login,
            transition: None,
            login: None,
            library: library::State::new(),
            friends: friends::State::new(),
            cloud: cloud::State::new(),
            achievements: achievements::State::new(),
            store: store::State::new(),
            workshop: workshop::State::new(),
            screenshots: screenshots::State::new(),
            notifications: Vec::new(),
            notifications_open: false,
            notifications_opened_at: Instant::now(),
            speed_schedule: saved.speed_schedule,
            ach_requested: None,
            steam_link_checked: None,
            props_tab: PropsTab::General,
            launch_input: String::new(),
            minimize_to_tray: saved.minimize_to_tray,
            start_with_windows: saved.start_with_windows,
            developer_mode: saved.developer_mode,
            tray_installed: false,
            quitting: false,
            account: None,
            remember_me: false,
            accent: Accent::default(),
            speed_limit: SpeedLimit::Unlimited,
            install_dir: steam_backend::default_install_dir(),
            dir_input: String::new(),
            nav: NavDestination::Library,
            view_transition: None,
            presence: Presence::Online,
            profile: None,
            dialog: None,
            snack: None,
            details_for: None,
            pending_achievement: None,
            update: update::State::Checking,
            update_manual: false,
            big_picture: big_picture::State::new(),
            // gilrs enumerates controllers once at startup; a gamepad
            // plugged in later is picked up by gilrs' own hotplug handling
            // on the next poll. Failure here (no supported backend) just
            // means Big Picture falls back to the keyboard.
            gamepad: gilrs::Gilrs::new().ok(),
        };

        let capture_window_id = iced::window::oldest().map(|id| {
            Message::WindowOpened(id.expect("the application's own main window should already be open"))
        });
        // Check for a newer RustySteam release in the background.
        let update_check = Task::perform(update::check(), Message::UpdateChecked);
        // The backend actor runs as a startup task for the whole app run. It
        // also reads a saved session (if any) and signs in with its token.
        (app, Task::batch([capture_window_id, run_backend.discard(), update_check]))
    }

    /// Ask GitHub for the latest release. `manual` checks show a snackbar
    /// when the build is current or when the check fails.
    fn start_update_check(&mut self, manual: bool) -> Task<Message> {
        if matches!(self.update, update::State::Checking) {
            return Task::none();
        }
        self.update = update::State::Checking;
        self.update_manual = manual;
        Task::perform(update::check(), Message::UpdateChecked)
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

    pub fn subscription(&self) -> Subscription<Message> {
        // Backend events arrive for the whole app run. The frame timer only
        // ticks while something really moves, so an idle window draws
        // nothing. Widget-local motion (hover, ripple, switches, pop
        // checks) requests its own redraws from the redraw event instead.
        let frames = if self.is_animating() || self.friends.any_typing() {
            iced::window::frames().map(|_| Message::Frame)
        } else if self.snack.is_some() {
            // A visible snackbar waits 4 s before it slides away: check its
            // deadline a few times per second instead of drawing every frame.
            iced::time::every(Duration::from_millis(250)).map(|_| Message::Frame)
        } else {
            Subscription::none()
        };
        let close_requests = iced::window::close_requests().map(Message::CloseRequested);
        let tray_poll = if self.tray_installed {
            iced::time::every(Duration::from_millis(250)).map(|_| Message::TrayPoll)
        } else {
            Subscription::none()
        };
        let capture_poll = if cfg!(windows) && self.library.playing().is_some() {
            iced::time::every(Duration::from_millis(100)).map(|_| Message::CapturePoll)
        } else {
            Subscription::none()
        };
        // Big Picture's D-pad/arrow-key focus model: both only matter while
        // that screen is open, so they cost nothing the rest of the time.
        let big_picture_keys = if self.screen == ScreenKind::BigPicture {
            iced::keyboard::listen().filter_map(|event| match event {
                iced::keyboard::Event::KeyPressed { key, .. } => {
                    big_picture_key_action(&key).map(|action| Message::BigPicture(big_picture::Message::Action(action)))
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        let gamepad_poll = if self.screen == ScreenKind::BigPicture && self.gamepad.is_some() {
            iced::time::every(Duration::from_millis(33)).map(|_| Message::GamepadPoll)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            self.backend.subscription().map(|event| Message::Backend(Box::new(event))),
            frames,
            close_requests,
            tray_poll,
            capture_poll,
            big_picture_keys,
            gamepad_poll,
        ])
    }

    /// Whether any app-level animation or timer still needs frames.
    fn is_animating(&self) -> bool {
        let now = Instant::now();
        self.transition.is_some()
            || self.view_transition.is_some()
            || self.dialog.as_ref().is_some_and(|dialog| {
                dialog.closing_at.is_some()
                    || dialog.morph.is_some()
                    || now.saturating_duration_since(dialog.opened_at) < DIALOG_IN
            })
            || self.profile.as_ref().is_some_and(|profile| match profile.closing_at {
                None => now.saturating_duration_since(profile.opened_at) < SNACK_IN,
                Some(closing_at) => now.saturating_duration_since(closing_at) < SNACK_OUT,
            })
            || self.snack.as_ref().is_some_and(|snack| match snack.closing_at {
                None => now.saturating_duration_since(snack.shown_at) < SNACK_IN,
                Some(closing_at) => now.saturating_duration_since(closing_at) < SNACK_OUT,
            })
            || (self.notifications_open
                && now.saturating_duration_since(self.notifications_opened_at) < SNACK_IN)
            || (self.screen == ScreenKind::Login && self.login.as_ref().is_some_and(|state| state.is_animating(now)))
            || (self.screen == ScreenKind::Main && self.library.is_animating(now))
            || (self.screen == ScreenKind::Main && self.store.is_animating())
            || (self.screen == ScreenKind::Main && self.workshop.is_animating())
            || (self.screen == ScreenKind::Main && self.achievements.any_saving())
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                self.window_id = Some(id);
                if self.minimize_to_tray && !self.tray_installed {
                    self.tray_installed = tray::install();
                }
                self.enter_login_if_ready();
                Task::none()
            }
            Message::CloseRequested(_id) => self.hide_or_close(),
            Message::TrayPoll => self.handle_tray_poll(),
            Message::PropsTabSelected(tab) => {
                self.select_props_tab(tab);
                Task::none()
            }
            Message::LaunchOptionsChanged(value) => {
                self.launch_input = value;
                Task::none()
            }
            Message::LaunchOptionsSave => {
                self.save_launch_options();
                Task::none()
            }
            Message::OpenFolder(path) => {
                open_folder(&path);
                Task::none()
            }
            Message::VerifyRequested(id) => {
                self.backend.send(Command::Verify { app_id: id });
                self.show_snack(format!("Checking the files of {}…", self.game_title(id)), None);
                Task::none()
            }
            Message::VerifyCancel(id) => {
                self.backend.send(Command::CancelDownload { app_id: id });
                Task::none()
            }
            Message::Frame => {
                self.on_frame();
                Task::none()
            }
            Message::Backend(event) => {
                self.handle_backend(*event);
                Task::none()
            }
            Message::TitleBar(msg) => self.handle_title_bar(msg),
            Message::NavSelected(dest) => {
                if self.screen == ScreenKind::Main && self.nav != dest {
                    self.go_nav(dest);
                }
                Task::none()
            }
            Message::Login(msg) => {
                if let Some(state) = self.login.as_mut() {
                    match state.update(msg) {
                        login::Outcome::Command(command) => self.backend.send(command),
                        login::Outcome::None | login::Outcome::LoggedIn => {}
                    }
                }
                Task::none()
            }
            Message::Library(msg) => {
                self.handle_library(msg);
                Task::none()
            }
            Message::Friends(msg) => {
                self.handle_friends(msg);
                Task::none()
            }
            Message::Cloud(msg) => {
                self.handle_cloud(msg);
                Task::none()
            }
            Message::Achievements(msg) => {
                self.handle_achievements(msg);
                Task::none()
            }
            Message::Store(msg) => {
                self.handle_store(msg);
                Task::none()
            }
            Message::Workshop(msg) => {
                self.handle_workshop(msg);
                Task::none()
            }
            Message::Screenshots(msg) => {
                self.handle_screenshots(msg);
                Task::none()
            }
            Message::NotificationsToggle => {
                if self.notifications_open {
                    self.notifications_open = false;
                } else {
                    self.notifications_open = true;
                    self.notifications_opened_at = Instant::now();
                    if self.notifications.iter().any(|item| !item.read) {
                        self.backend.send(Command::NotificationsMarkRead);
                    }
                }
                Task::none()
            }
            Message::NotificationsNoop => Task::none(),
            Message::NotificationsClear(id) => {
                self.backend.send(Command::NotificationsClear { id });
                Task::none()
            }
            Message::CapturePoll => {
                let playing = self.library.playing().map(|game| game.app_id.0);
                if let Some((app_id, path)) = capture::maybe_capture(playing) {
                    self.show_snack(format!("Screenshot saved · {}", path), None);
                    let captured_id = AppId(app_id);
                    if self.screenshots.game == Some(captured_id) {
                        self.screenshots.loading = true;
                        self.backend.send(Command::ScreenshotsList { app_id: captured_id });
                    } else if self.screenshots.game.is_none() && self.screenshots.cache.contains_key(&captured_id) {
                        self.screenshots.pending.insert(captured_id);
                        self.backend.send(Command::ScreenshotsList { app_id: captured_id });
                    }
                }
                Task::none()
            }
            Message::Downloads(msg) => {
                self.handle_downloads(msg);
                Task::none()
            }
            Message::Settings(msg) => {
                if matches!(msg, settings::Message::CheckUpdateRequested) {
                    return self.start_update_check(true);
                }
                self.handle_settings(msg);
                Task::none()
            }
            Message::UpdateChecked(result) => {
                self.on_update_checked(result);
                Task::none()
            }
            Message::DialogClose | Message::DialogScrim => {
                self.close_dialog();
                self.pending_achievement = None;
                Task::none()
            }
            Message::DialogNoop => Task::none(),
            Message::InstallConfirm(id) => {
                self.confirm_install(id);
                Task::none()
            }
            Message::CancelConfirm(id) => {
                self.confirm_cancel(id);
                Task::none()
            }
            Message::SignOutConfirm => {
                self.confirm_sign_out();
                Task::none()
            }
            Message::DirInputChanged(value) => {
                self.dir_input = value;
                Task::none()
            }
            Message::DirSave => {
                self.save_dir();
                Task::none()
            }
            Message::UninstallAsk(id) => {
                self.open_dialog(DialogKind::Uninstall(id));
                Task::none()
            }
            Message::UninstallConfirm(id) => {
                self.confirm_uninstall(id);
                Task::none()
            }
            Message::AchievementToggleConfirm => {
                self.close_dialog();
                let Some((app_id, internal_name, _name, unlocked)) = self.pending_achievement.take() else {
                    return Task::none();
                };
                if !self.developer_mode {
                    self.show_snack("Developer mode is off. Turn it on in Settings to change achievements.", None);
                    return Task::none();
                }
                self.achievements.saving = Some((app_id, internal_name.clone()));
                self.backend.send(Command::AchievementSet { app_id, internal_name, unlocked });
                Task::none()
            }
            Message::ProfileToggle => {
                self.toggle_profile();
                Task::none()
            }
            Message::SetPresence(presence) => {
                self.presence = presence;
                self.close_profile();
                Task::none()
            }
            Message::ProfileSettings => {
                self.close_profile();
                self.go_nav(NavDestination::Settings);
                Task::none()
            }
            Message::SnackAction => {
                self.run_snack_action();
                Task::none()
            }
            Message::BigPictureEnter => {
                if self.screen == ScreenKind::Main {
                    self.enter_big_picture()
                } else {
                    Task::none()
                }
            }
            Message::BigPicture(msg) => match msg {
                big_picture::Message::Focus(index) => {
                    self.big_picture.focus(index, self.library.games().len());
                    Task::none()
                }
                big_picture::Message::Action(action) => self.handle_big_picture_action(action),
            },
            Message::GamepadPoll => {
                // Drain first (borrows `self.gamepad`), *then* act on what
                // was collected - acting needs `&mut self` itself, which a
                // live borrow of `self.gamepad` would conflict with.
                let mut actions = Vec::new();
                if let Some(gilrs) = self.gamepad.as_mut() {
                    while let Some(ev) = gilrs.next_event() {
                        if let gilrs::EventType::ButtonPressed(button, _) = ev.event {
                            if let Some(action) = gamepad_button_action(button) {
                                actions.push(action);
                            }
                        }
                    }
                }
                Task::batch(actions.into_iter().map(|action| self.handle_big_picture_action(action)))
            }
        }
    }

    // -- lifecycle --------------------------------------------------------

    /// Show the sign-in screen once the window is up. A saved session is
    /// handled by the backend: the login screen receives `ResumingSession`
    /// (it shows the connecting view) or `LoggedIn` straight away.
    fn enter_login_if_ready(&mut self) {
        if self.booted || self.window_id.is_none() {
            return;
        }
        self.login = Some(Box::new(login::State::new()));
        self.screen = ScreenKind::Login;
        self.booted = true;
        // The form and the QR code share the screen: ask for the QR code at
        // once. A saved session still signs in first (the backend knows).
        self.backend.send(Command::LoginQr { remember: self.remember_me });
    }

    fn on_frame(&mut self) {
        let now = Instant::now();

        // Finish closing animations.
        if let Some(dialog) = &self.dialog {
            if let Some(closing) = dialog.closing_at {
                if now.saturating_duration_since(closing) >= DIALOG_OUT {
                    self.dialog = None;
                }
            }
        }
        if let Some(dialog) = &mut self.dialog {
            if let Some(morph) = &dialog.morph {
                if now.saturating_duration_since(morph.started) >= DIALOG_MORPH {
                    dialog.morph = None;
                }
            }
        }
        if let Some(profile) = &self.profile {
            if let Some(closing) = profile.closing_at {
                if now.saturating_duration_since(closing) >= SNACK_OUT {
                    self.profile = None;
                }
            }
        }
        if let Some(snack) = &mut self.snack {
            if snack.closing_at.is_none() && now.saturating_duration_since(snack.shown_at) >= Duration::from_millis(4000) {
                snack.closing_at = Some(now);
            }
        }
        if let Some(snack) = &self.snack {
            if let Some(closing) = snack.closing_at {
                if now.saturating_duration_since(closing) >= SNACK_OUT {
                    self.snack = None;
                }
            }
        }
        if let Some(vt) = &self.view_transition {
            if now.saturating_duration_since(vt.started) >= VIEW_NAV {
                self.view_transition = None;
            }
        }
        if let Some(transition) = &self.transition {
            if now.saturating_duration_since(transition.started) >= VIEW_TOTAL {
                self.transition = None;
            }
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
            title_bar::Message::Close => self.hide_or_close(),
        }
    }

    /// Hide the window to the tray when that is switched on, or while a
    /// download or file check runs, otherwise close the app.
    fn hide_or_close(&mut self) -> Task<Message> {
        let Some(id) = self.window_id else {
            return Task::none();
        };
        if self.quitting {
            return iced::window::close(id);
        }
        // A running download, file check or game keeps going in the tray,
        // even when "Minimize to tray" is off.
        let working = self.library.has_background_work();
        if self.minimize_to_tray || working {
            if !self.tray_installed {
                self.tray_installed = tray::install();
            }
            if self.tray_installed {
                return iced::window::set_mode(id, iced::window::Mode::Hidden);
            }
        }
        iced::window::close(id)
    }

    /// Open the window again or quit when the tray was used.
    fn handle_tray_poll(&mut self) -> Task<Message> {
        match tray::poll() {
            Some(tray::TrayAction::Open) => {
                let Some(id) = self.window_id else {
                    return Task::none();
                };
                Task::batch([
                    iced::window::set_mode(id, iced::window::Mode::Windowed),
                    iced::window::gain_focus(id),
                ])
            }
            Some(tray::TrayAction::Quit) => {
                self.quitting = true;
                match self.window_id {
                    Some(id) => iced::window::close(id),
                    None => Task::none(),
                }
            }
            None => Task::none(),
        }
    }

    /// Switch the per-game settings to another tab; the Cloud saves tab
    /// reads Steam Cloud the first time it opens, and the Achievements tab
    /// always reads the latest unlock state from Steam.
    fn select_props_tab(&mut self, tab: PropsTab) {
        self.props_tab = tab;
        let Some(id) = self.dialog.as_ref().and_then(|dialog| match dialog.kind {
            DialogKind::Properties(id) => Some(id),
            _ => None,
        }) else {
            return;
        };
        match tab {
            PropsTab::Cloud => {
                let loaded = self.cloud.selected == Some(id)
                    && self.cloud.snapshot.as_ref().map(|snapshot| snapshot.app_id == id).unwrap_or(false);
                if !loaded {
                    self.cloud.select_game(id);
                    self.cloud.snapshot = None;
                    self.backend.send(Command::CloudInspect { app_id: id });
                }
            }
            PropsTab::Achievements => {
                self.achievements.filter = achievements::Filter::All;
                self.backend.send(Command::AchievementsLoad { app_id: id });
            }
            PropsTab::General | PropsTab::Files => {}
        }
    }

    fn save_launch_options(&mut self) {
        let Some(id) = self.dialog.as_ref().and_then(|dialog| match dialog.kind {
            DialogKind::Properties(id) => Some(id),
            _ => None,
        }) else {
            return;
        };
        self.backend.send(Command::SetLaunchOptions {
            app_id: id,
            text: self.launch_input.clone(),
        });
        self.show_snack("Launch options saved", None);
    }

    fn finish_login(&mut self, account: Account, remember: bool) {
        self.remember_me = remember;
        self.details_for = None;
        self.ach_requested = None;
        self.steam_link_checked = None;
        self.pending_achievement = None;
        let persona = account.persona_name.clone();
        self.account = Some(account);
        self.friends.reset();
        self.cloud.reset();
        self.achievements.reset();
        self.store.reset_account();
        self.workshop.reset_account();
        self.screenshots = screenshots::State::new();
        self.notifications.clear();
        self.notifications_open = false;
        self.library.clear_steamworks();
        self.nav = NavDestination::Library;
        self.view_transition = None;
        self.profile = None;
        self.dialog = None;
        self.screen = ScreenKind::Main;
        self.transition = Some(Transition { started: Instant::now() });
        self.show_snack(format!("Welcome back, {persona}"), None);
        self.request_achievements_for_selected();
        self.request_steam_link_for_selected();
    }

    // -- backend events ----------------------------------------------------

    fn handle_backend(&mut self, event: backend::Event) {
        match event {
            backend::Event::Connection(ConnectionState::Offline) => {
                self.show_snack(steam_backend::OFFLINE_MESSAGE, None);
            }
            backend::Event::Connection(_) => {}
            backend::Event::ResumingSession => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_resuming();
                    }
                }
            }
            backend::Event::SessionSaveFailed => {
                self.remember_me = false;
                self.show_snack("Could not save the session. Check access to your AppData folder.", None);
            }
            backend::Event::LoginStep(step) => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_step(step);
                    }
                }
            }
            backend::Event::Guard(prompt) => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_guard(prompt);
                    }
                }
            }
            backend::Event::LoginQr { url } => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_qr(url);
                    }
                }
            }
            backend::Event::LoginQrFailed { message } => {
                // The QR panel shows the message and a Refresh button; the
                // password form stays as the user left it.
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_qr_failed(message);
                    }
                }
            }
            backend::Event::LoggedIn { account, remember } => {
                if self.screen == ScreenKind::Login {
                    // The backend knows whether the session is saved (it also
                    // signs in with a saved token before the form exists).
                    if let Some(state) = self.login.as_mut() {
                        let _ = state.on_logged_in();
                    }
                    self.finish_login(account, remember);
                }
            }
            backend::Event::LoginFailed { kind, message } => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        // When the form comes back, the QR code beside it is
                        // made again (a password try replaced the QR sign-in).
                        if let login::Outcome::Command(command) = state.on_failed(kind, message.clone()) {
                            self.backend.send(command);
                        }
                    }
                    // A wrong password or code is shown at the field itself;
                    // everything else (no connection, timeout, ...) also gets
                    // a friendly message in the snackbar.
                    if !matches!(kind, LoginErrorKind::Credentials | LoginErrorKind::GuardCode) {
                        self.show_snack(message, None);
                    }
                }
            }
            backend::Event::Library(snapshot) => {
                self.install_dir = snapshot.install_dir.clone();
                self.library.apply_snapshot(snapshot);
                self.request_details_for_selected();
                self.request_achievements_for_selected();
                self.request_steam_link_for_selected();
            }
            backend::Event::DownloadStarted { app_id } => {
                self.show_snack(format!("Download started: {}", self.game_title(app_id)), None);
            }
            backend::Event::Queued { app_id } => {
                self.show_snack(format!("Added to the queue: {}", self.game_title(app_id)), None);
            }
            backend::Event::DownloadFailed { message, .. } => {
                self.show_snack(message, None);
            }
            backend::Event::DownloadCompleted { app_id } => {
                self.show_snack(
                    format!("{} is installed", self.game_title(app_id)),
                    Some(("Play".into(), SnackAction::PlayCompleted(app_id))),
                );
            }
            backend::Event::DownloadCancelled { app_id, was_active } => {
                let title = self.game_title(app_id);
                if was_active {
                    self.show_snack(format!("Download cancelled: {title}"), None);
                } else {
                    self.show_snack(format!("Removed from the queue: {title}"), None);
                }
            }
            backend::Event::Uninstalled { app_id } => {
                self.show_snack(format!("{} removed", self.game_title(app_id)), None);
            }
            backend::Event::UninstallFailed { app_id, message } => {
                self.show_snack(format!("{}: {message}", self.game_title(app_id)), None);
            }
            backend::Event::Launched { app_id } => {
                self.show_snack(format!("{} started · have fun!", self.game_title(app_id)), None);
            }
            backend::Event::LaunchFailed { message, .. } => {
                self.show_snack(message, None);
            }
            backend::Event::Stopped { app_id } => {
                self.show_snack(format!("{} stopped", self.game_title(app_id)), None);
            }
            backend::Event::SteamLink { app_id, steamworks } => self.library.set_steamworks(app_id, steamworks),
            backend::Event::SteamLaunch { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(format!("Steam is opening {title}…"), None),
                }
            }
            backend::Event::InstallDirChanged => {
                self.show_snack("Install folder updated", None);
            }
            backend::Event::Friends(snapshot) => self.friends.apply(snapshot),
            backend::Event::Profile(profile) => {
                if !profile.avatar_url.is_empty() {
                    self.backend.send(Command::StoreImage { url: profile.avatar_url.clone() });
                }
                self.friends.apply_profile(*profile);
            }
            backend::Event::Blocked { friend_id, blocked, failed } => {
                let name = self
                    .friends
                    .snapshot
                    .friends
                    .iter()
                    .find(|friend| friend.steam_id == friend_id)
                    .map(|friend| friend.name.clone())
                    .unwrap_or_else(|| "Friend".to_string());
                match failed {
                    Some(message) => self.show_snack(format!("{name}: {message}"), None),
                    None if blocked => self.show_snack(format!("{name} is blocked on Steam"), None),
                    None => self.show_snack(format!("{name} is unblocked"), None),
                }
            }
            backend::Event::GroupFailed { group_id: _, message } => {
                self.show_snack(message, None);
            }
            backend::Event::Notifications(list) => {
                self.notifications = list;
            }
            backend::Event::Screenshots { app_id, items } => self.screenshots.apply(app_id, items),
            backend::Event::ChatFailed { friend_id, message } => {
                let name = self
                    .friends
                    .snapshot
                    .friends
                    .iter()
                    .find(|friend| friend.steam_id == friend_id)
                    .map(|friend| friend.name.clone());
                let text = match name {
                    Some(name) => format!("Message to {name} failed: {message}"),
                    None => message,
                };
                self.show_snack(text, None);
            }
            backend::Event::Verified { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(format!("{title}: files checked"), None),
                }
            }
            backend::Event::UpdateEnded { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(
                        format!("{title} is updated"),
                        Some(("Play".into(), SnackAction::PlayCompleted(app_id))),
                    ),
                }
            }
            backend::Event::CacheCleared { bytes } => {
                self.store.reset_image_cache();
                for url in self.store.sync_images() {
                    self.backend.send(Command::StoreImage { url });
                }
                self.workshop.reset_image_cache();
                for url in self.workshop.sync_images() {
                    self.backend.send(Command::StoreImage { url });
                }
                self.show_snack(format!("Cache cleared · {} freed", fmt_disk_bytes(bytes)), None);
            }
            backend::Event::AutostartFailed { message } => {
                self.start_with_windows = false;
                self.show_snack(format!("Could not change the Windows startup entry: {message}"), None);
            }
            backend::Event::Cloud(snapshot) => self.cloud.apply(snapshot),
            backend::Event::Achievements(snapshot) => self.achievements.apply(snapshot),
            backend::Event::AchievementSet { app_id, internal_name, unlocked, failed } => {
                self.achievements.clear_saving(app_id, &internal_name);
                match failed {
                    Some(message) => self.show_snack(format!("Could not save the achievement: {message}"), None),
                    None => {
                        let name = self
                            .achievements
                            .get(app_id)
                            .and_then(|snapshot| {
                                snapshot
                                    .achievements
                                    .iter()
                                    .find(|achievement| achievement.internal_name == internal_name)
                                    .map(|achievement| achievement.name.clone())
                            })
                            .unwrap_or_default();
                        let label = if name.is_empty() {
                            "Achievement".to_string()
                        } else {
                            format!("“{name}”")
                        };
                        if unlocked {
                            self.show_snack(format!("{label} unlocked · saved to Steam"), None);
                        } else {
                            self.show_snack(format!("{label} locked · saved to Steam"), None);
                        }
                    }
                }
            }
            backend::Event::Store(event) => {
                // Preview images use the Store image queue; the Workshop screen
                // takes the ones it asked for.
                if let steam_backend::StoreEvent::Image { url, path } = &event {
                    self.workshop.on_image(url, path.as_deref());
                    self.friends.on_image(url, path.as_deref());
                }
                let applied = self.store.on_event(event);
                for url in applied.image_urls {
                    self.backend.send(Command::StoreImage { url });
                }
                if let Some(message) = applied.snackbar {
                    self.show_snack(message, None);
                }
            }
            backend::Event::Workshop(event) => {
                let applied = self.workshop.on_event(event);
                for url in applied.image_urls {
                    self.backend.send(Command::StoreImage { url });
                }
                if !applied.details.is_empty() {
                    self.backend.send(Command::WorkshopDetails { ids: applied.details });
                }
                if let Some(message) = applied.snackbar {
                    self.show_snack(message, None);
                }
            }
            backend::Event::SignedOut => self.apply_signed_out(),
        }
    }

    /// Ask the backend for the developer, genre and description of the game
    /// that is selected now (once per game).
    fn request_details_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if game.developer.is_empty()
            && game.genre.is_empty()
            && game.description.is_empty()
            && self.details_for != Some(game.app_id)
        {
            self.details_for = Some(game.app_id);
            self.backend.send(Command::RequestDetails { app_id: game.app_id });
        }
    }

    /// Ask the backend whether the selected installed game ships the Steam
    /// client library, so the detail pane can offer "Launch via Steam".
    fn request_steam_link_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if !matches!(game.status, InstallStatus::Installed { .. }) {
            // Check again once the game is installed.
            self.steam_link_checked = None;
            return;
        }
        if self.steam_link_checked != Some(game.app_id) {
            self.steam_link_checked = Some(game.app_id);
            self.backend.send(Command::SteamLinkCheck { app_id: game.app_id });
        }
    }

    fn game_title(&self, id: AppId) -> String {
        self.library.game(id).map(|g| g.name.clone()).unwrap_or_default()
    }

    /// The backend confirmed the sign-out: reset the session and slide back
    /// to the sign-in screen with the previous account name filled in.
    fn apply_signed_out(&mut self) {
        let persona = self.account.as_ref().map(|a| a.persona_name.clone()).unwrap_or_default();
        self.remember_me = false;
        self.details_for = None;
        self.ach_requested = None;
        self.steam_link_checked = None;
        self.pending_achievement = None;
        self.account = None;
        self.friends.reset();
        self.cloud.reset();
        self.achievements.reset();
        self.store.reset_account();
        self.workshop.reset_account();
        self.screenshots = screenshots::State::new();
        self.notifications.clear();
        self.notifications_open = false;
        self.library.clear_steamworks();
        self.presence = Presence::Online;
        self.dialog = None;
        self.snack = None;
        self.profile = None;
        self.view_transition = None;
        self.login = Some(Box::new(login::State::for_sign_out(persona)));
        self.screen = ScreenKind::Login;
        self.transition = Some(Transition { started: Instant::now() });
        // Show a QR code beside the form again.
        self.backend.send(Command::LoginQr { remember: false });
    }

    // -- library / downloads / settings -----------------------------------

    fn handle_library(&mut self, msg: library::Message) {
        match msg {
            library::Message::PrimaryAction(id) => self.primary_action(id),
            library::Message::PauseToggled(id) => self.backend.send(Command::PauseToggle { app_id: id }),
            library::Message::CancelRequested(id) => self.open_dialog(DialogKind::CancelDownload(id)),
            library::Message::PropertiesRequested(id) => {
                self.props_tab = PropsTab::General;
                self.launch_input = self.library.game(id).map(|game| game.launch_options.clone()).unwrap_or_default();
                self.open_dialog(DialogKind::Properties(id));
            }
            library::Message::GameSelected(id) => {
                self.library.update(library::Message::GameSelected(id));
                self.request_details_for_selected();
                self.request_achievements_for_selected();
                self.request_steam_link_for_selected();
            }
            library::Message::LaunchViaSteam(id) => {
                self.backend.send(Command::LaunchViaSteam { app_id: id });
            }
            library::Message::OpenWorkshop(id) => {
                self.library.update(library::Message::GameSelected(id));
                self.go_nav(NavDestination::Workshop);
                // The game page asks for the Workshop of this game.
                let game = self.library.game(id).map(|game| (id, game.name.clone()));
                for command in self.workshop.choose_game(game) {
                    self.backend.send(command);
                }
            }
            library::Message::Achievements(msg) => self.handle_achievements(msg),
            other => self.library.update(other),
        }
    }

    fn primary_action(&mut self, id: AppId) {
        let Some(game) = self.library.game(id) else {
            return;
        };
        match game.status {
            InstallStatus::Installing { .. }
            | InstallStatus::Paused { .. }
            | InstallStatus::Updating { .. }
            | InstallStatus::Queued => {
                self.go_nav(NavDestination::Downloads);
            }
            InstallStatus::Running => self.backend.send(Command::Stop { app_id: id }),
            InstallStatus::NotInstalled | InstallStatus::Failed { .. } => {
                self.open_dialog(DialogKind::Install(id));
            }
            InstallStatus::Installed { .. } => {
                if self.library.has_update(id) {
                    self.backend.send(Command::Update { app_id: id });
                } else {
                    self.backend.send(Command::Launch { app_id: id });
                }
            }
            InstallStatus::Verifying { .. } => {
                self.props_tab = PropsTab::Files;
                self.open_dialog(DialogKind::Properties(id));
            }
            InstallStatus::Launching => {}
        }
    }

    fn handle_friends(&mut self, msg: friends::Message) {
        match msg {
            friends::Message::FriendSelected(id) => {
                if self.friends.selected != Some(id) {
                    self.friends.select(id);
                    self.backend.send(Command::ChatOpen { friend_id: id });
                }
            }
            friends::Message::DraftChanged(text) => self.friends.draft = text,
            friends::Message::Send => {
                if let Some((friend_id, text)) = self.friends.take_draft() {
                    self.backend.send(Command::ChatSend { friend_id, text });
                }
            }
            friends::Message::SortChanged(sort) => self.friends.set_sort(sort),
            friends::Message::ToggleSortMenu => self.friends.toggle_sort_menu(),
            friends::Message::TabSelected(tab) => {
                self.friends.select_tab(tab);
                if tab == friends::FriendsTab::Groups {
                    self.backend.send(Command::GroupList);
                }
            }
            friends::Message::LoadProfile(id) => {
                self.friends.profile_for = Some(id);
                self.friends.profile_loading = true;
                self.friends.profile = None;
                self.friends.avatar_path = None;
                self.backend.send(Command::FriendProfile { friend_id: id });
            }
            friends::Message::CloseProfile => {
                self.friends.profile = None;
                self.friends.profile_for = None;
                self.friends.profile_loading = false;
            }
            friends::Message::Block(id, block) => {
                self.backend.send(if block {
                    Command::FriendBlock { friend_id: id }
                } else {
                    Command::FriendUnblock { friend_id: id }
                });
            }
            friends::Message::GroupSelected(id) => {
                self.friends.group_invite_open = false;
                self.friends.group_create_open = false;
                self.backend.send(Command::GroupOpen { group_id: id });
            }
            friends::Message::GroupDraftChanged(text) => self.friends.group_draft = text,
            friends::Message::GroupSend => {
                if let Some((group_id, text)) = self.friends.take_group_draft() {
                    self.backend.send(Command::GroupSend { group_id, text });
                }
            }
            friends::Message::GroupCreateToggle => {
                self.friends.group_create_open = !self.friends.group_create_open;
                self.friends.group_invite_open = false;
                if self.friends.group_create_open {
                    self.friends.group_create_name.clear();
                    self.friends.group_create_friends.clear();
                }
            }
            friends::Message::GroupCreateName(value) => self.friends.group_create_name = value,
            friends::Message::GroupCreateFriend(id) => {
                if let Some(pos) = self.friends.group_create_friends.iter().position(|friend| *friend == id) {
                    self.friends.group_create_friends.remove(pos);
                } else {
                    self.friends.group_create_friends.push(id);
                }
            }
            friends::Message::GroupCreateSubmit => {
                let name = self.friends.group_create_name.trim().to_string();
                if !name.is_empty() {
                    let friends = self.friends.group_create_friends.clone();
                    self.backend.send(Command::GroupCreate { name, friends });
                    self.friends.group_create_open = false;
                    self.friends.group_create_name.clear();
                    self.friends.group_create_friends.clear();
                }
            }
            friends::Message::GroupLeave(id) => {
                self.backend.send(Command::GroupLeave { group_id: id });
            }
            friends::Message::GroupInviteToggle => {
                self.friends.group_invite_open = !self.friends.group_invite_open;
            }
            friends::Message::GroupInvite(id) => {
                let group_id = self.friends.snapshot.open_group;
                if group_id != 0 {
                    self.backend.send(Command::GroupInvite { group_id, friend_id: id });
                }
                self.friends.group_invite_open = false;
            }
            friends::Message::GroupReload => self.backend.send(Command::GroupList),
        }
    }

    fn handle_screenshots(&mut self, msg: screenshots::Message) {
        match msg {
            screenshots::Message::ChooseGame(app_id) => {
                self.screenshots.open_game(app_id);
                self.backend.send(Command::ScreenshotsList { app_id });
            }
            screenshots::Message::ChooseAll => {
                if self.screenshots.overview_loaded {
                    // The lists are already known: show them at once. The
                    // Refresh button reads every game again.
                    self.screenshots.show_all();
                } else {
                    self.load_all_screenshots();
                }
            }
            screenshots::Message::QueryChanged(query) => self.screenshots.query = query,
            screenshots::Message::Refresh => match self.screenshots.game {
                Some(app_id) => {
                    self.screenshots.loading = true;
                    self.backend.send(Command::ScreenshotsList { app_id });
                }
                None => self.load_all_screenshots(),
            },
            screenshots::Message::Select(index) => self.screenshots.selected = index,
            screenshots::Message::Prev => self.screenshots.step(-1),
            screenshots::Message::Next => self.screenshots.step(1),
            screenshots::Message::OpenFolder => {
                if let Some(app_id) = self.screenshots.game {
                    let dir = steam_backend::screenshots_dir(app_id.0);
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir.to_string_lossy());
                }
            }
            screenshots::Message::ShowInFolder => {
                let folder = self
                    .screenshots
                    .current()
                    .and_then(|shot| std::path::Path::new(&shot.path).parent().map(|parent| parent.to_string_lossy().into_owned()));
                if let Some(folder) = folder {
                    open_folder(&folder);
                }
            }
            screenshots::Message::OpenScreenshot => {
                let path = self.screenshots.current().map(|shot| shot.path.clone());
                if let Some(path) = path {
                    open_file(&path);
                }
            }
        }
    }

    /// Ask the backend for the screenshots of every game in the library, so
    /// the "All games" view can group them per game.
    fn load_all_screenshots(&mut self) {
        self.screenshots.show_all();
        self.screenshots.pending.clear();
        let ids: Vec<AppId> = self.library.all_games().iter().map(|game| game.app_id).collect();
        for app_id in ids {
            self.screenshots.pending.insert(app_id);
            self.backend.send(Command::ScreenshotsList { app_id });
        }
        if self.screenshots.pending.is_empty() {
            self.screenshots.overview_loaded = true;
        }
    }

    /// Refresh the games the overview already knows about. A first visit
    /// loads the whole library; after that only games with screenshots are
    /// read again, so switching tabs stays fast.
    fn refresh_overview_on_enter(&mut self) {
        if !self.screenshots.overview_loaded {
            self.load_all_screenshots();
            return;
        }
        let ids: Vec<AppId> = self
            .screenshots
            .cache
            .iter()
            .filter(|(_, items)| !items.is_empty())
            .map(|(app_id, _)| *app_id)
            .collect();
        for app_id in ids {
            self.screenshots.pending.insert(app_id);
            self.backend.send(Command::ScreenshotsList { app_id });
        }
    }

    fn handle_cloud(&mut self, msg: cloud::Message) {
        match msg {
            cloud::Message::Refresh => {
                if let Some(app_id) = self.cloud.selected {
                    self.cloud.snapshot = None;
                    self.backend.send(Command::CloudInspect { app_id });
                }
            }
            cloud::Message::SyncNow => {
                if let Some(snapshot) = self.cloud.current() {
                    if snapshot.enabled && !snapshot.phase.is_busy() && snapshot.pending() > 0 {
                        let app_id = snapshot.app_id;
                        let conflicts = self.cloud.choice;
                        self.backend.send(Command::CloudSync { app_id, conflicts });
                    }
                }
            }
            cloud::Message::ChoiceChanged(choice) => self.cloud.choice = choice,
            cloud::Message::FileAction { raw_name, action } => {
                if let Some(app_id) = self.cloud.selected {
                    self.backend.send(Command::CloudSyncFile { app_id, name: raw_name, action });
                }
            }
            cloud::Message::OpenFolder(path) => open_folder(&path),
        }
    }

    /// Ask the backend for the achievements of the selected game (once per
    /// game), so the library can show the most recent unlocks.
    fn request_achievements_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if self.ach_requested != Some(game.app_id) {
            self.ach_requested = Some(game.app_id);
            self.backend.send(Command::AchievementsLoad { app_id: game.app_id });
        }
    }

    fn handle_achievements(&mut self, msg: achievements::Message) {
        match msg {
            achievements::Message::FilterChanged(filter) => self.achievements.filter = filter,
            achievements::Message::Refresh(app_id) => {
                self.backend.send(Command::AchievementsLoad { app_id });
            }
            achievements::Message::Toggle { app_id, internal_name, unlocked } => {
                // Ask first: this writes to the real Steam account.
                let display_name = self
                    .achievements
                    .get(app_id)
                    .and_then(|snapshot| {
                        snapshot
                            .achievements
                            .iter()
                            .find(|achievement| achievement.internal_name == internal_name)
                            .map(|achievement| achievement.name.clone())
                    })
                    .unwrap_or_else(|| internal_name.clone());
                self.pending_achievement = Some((app_id, internal_name, display_name, unlocked));
                self.open_dialog(DialogKind::AchievementConfirm);
            }
            achievements::Message::OpenAll(app_id) => {
                self.props_tab = PropsTab::Achievements;
                self.achievements.filter = achievements::Filter::All;
                if let Some(game) = self.library.game(app_id) {
                    self.launch_input = game.launch_options.clone();
                }
                self.open_dialog(DialogKind::Properties(app_id));
                self.backend.send(Command::AchievementsLoad { app_id });
            }
        }
    }

    fn handle_downloads(&mut self, msg: downloads::Message) {
        match msg {
            downloads::Message::PauseAllToggled => self.backend.send(Command::PauseAllToggle),
            downloads::Message::PauseToggled(id) => self.backend.send(Command::PauseToggle { app_id: id }),
            downloads::Message::CancelRequested(id) => self.open_dialog(DialogKind::CancelDownload(id)),
            downloads::Message::QueueRemove(id) => self.backend.send(Command::CancelDownload { app_id: id }),
            downloads::Message::QueueMoveUp(id) => self.backend.send(Command::QueueMoveUp { app_id: id }),
            downloads::Message::QueueMoveDown(id) => self.backend.send(Command::QueueMoveDown { app_id: id }),
            downloads::Message::GoLibrary => self.go_nav(NavDestination::Library),
        }
    }

    fn handle_settings(&mut self, msg: settings::Message) {
        match msg {
            settings::Message::RememberToggled(value) => {
                self.remember_me = value;
                self.backend.send(Command::SetRememberSession(value));
            }
            settings::Message::SignOutRequested => {
                self.close_profile();
                self.open_dialog(DialogKind::SignOut);
            }
            settings::Message::AccentChanged(accent) => {
                self.accent = accent;
            }
            settings::Message::SpeedLimitChanged(limit) => {
                self.speed_limit = limit;
                self.backend.send(Command::SetSpeedLimit(limit));
            }
            settings::Message::SpeedScheduleChanged(schedule) => {
                self.speed_schedule = schedule;
                self.backend.send(Command::SetSpeedSchedule(schedule));
            }
            settings::Message::DirEditRequested => {
                self.dir_input = self.install_dir.clone();
                self.open_dialog(DialogKind::DirEdit);
            }
            settings::Message::MinimizeToTrayToggled(value) => {
                self.minimize_to_tray = value;
                if value {
                    self.tray_installed = tray::install();
                    if !self.tray_installed {
                        self.minimize_to_tray = false;
                        self.show_snack("The tray icon is only available on Windows.", None);
                    }
                }
                self.backend.send(Command::SetMinimizeToTray { enabled: self.minimize_to_tray });
            }
            settings::Message::StartWithWindowsToggled(value) => {
                self.start_with_windows = value;
                self.backend.send(Command::SetAutostart { enabled: value });
            }
            settings::Message::DeveloperModeToggled(value) => {
                self.developer_mode = value;
                self.backend.send(Command::SetDeveloperMode { enabled: value });
            }
            settings::Message::ClearCacheRequested => self.backend.send(Command::ClearCache),
            settings::Message::CheckUpdateRequested => {
                // Handled in `App::update`, because it starts a task.
            }
            settings::Message::InstallUpdateRequested => match &self.update {
                update::State::Available(info) => {
                    let url = info.installer_url.clone().unwrap_or_else(|| info.release_url.clone());
                    open_browser(&url);
                }
                _ => open_browser(update::RELEASES_PAGE),
            },
            settings::Message::OpenReleasesRequested => open_browser(update::RELEASES_PAGE),
            settings::Message::ReportBugRequested => open_browser(&update::bug_report_url()),
            settings::Message::OpenLogsRequested => {
                let dir = logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_folder(&dir.to_string_lossy());
            }
        }
    }

    /// Apply the result of an update check.
    fn on_update_checked(&mut self, result: Result<Option<update::UpdateInfo>, String>) {
        let manual = self.update_manual;
        match result {
            Ok(Some(info)) => {
                logging::log_line(&format!("update available: {}", info.version));
                let version = info.version.clone();
                self.update = update::State::Available(info);
                self.show_snack(format!("RustySteam {version} is available. See Settings > About."), None);
            }
            Ok(None) => {
                self.update = update::State::UpToDate;
                if manual {
                    self.show_snack(format!("RustySteam {} is the newest version.", update::CURRENT_VERSION), None);
                }
            }
            Err(error) => {
                logging::log_line(&format!("update check failed: {error}"));
                self.update = update::State::Failed(error.clone());
                if manual {
                    self.show_snack(format!("Update check failed: {error}"), None);
                }
            }
        }
    }

    fn handle_store(&mut self, msg: store::Message) {
        match msg {
            store::Message::SearchChanged(value) => self.store.search_changed(value),
            store::Message::SearchSubmit => {
                if let Some(command) = self.store.begin_search() {
                    self.backend.send(command);
                }
            }
            store::Message::SearchShowMore => {
                if let Some(command) = self.store.show_more_search() {
                    self.backend.send(command);
                }
            }
            store::Message::SearchClear => self.store.clear_search(),
            store::Message::OpenBrowse => self.store.open_browse(),
            store::Message::BrowseFilter(filter) => {
                if let Some(command) = self.store.select_browse_filter(filter) {
                    self.backend.send(command);
                }
            }
            store::Message::BrowseShowMore => {
                if let Some(command) = self.store.show_more_browse() {
                    self.backend.send(command);
                }
            }
            store::Message::BrowseRetry => {
                if let Some(command) = self.store.retry_browse() {
                    self.backend.send(command);
                }
            }
            store::Message::OpenWishlist => {
                for command in self.store.open_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::OpenGame(id) => {
                for command in self.store.open_game(id) {
                    self.backend.send(command);
                }
            }
            store::Message::Back => {
                self.store.back();
            }
            store::Message::WishlistToggle(id) => {
                if let Some(command) = self.store.toggle_wishlist(id) {
                    self.backend.send(command);
                }
            }
            store::Message::WishlistShowMore => {
                if let Some(command) = self.store.show_more_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::ClaimFree(id) => {
                if let Some(command) = self.store.claim_free(id) {
                    self.backend.send(command);
                }
            }
            store::Message::BuyOnSteam(id) => open_browser(&store::page_url(id)),
            store::Message::OpenUrl(url) => open_browser(&url),
            store::Message::ActivateOpen => self.store.activate_open(),
            store::Message::ActivateClose => self.store.activate_close(),
            store::Message::ActivateInput(value) => self.store.activate_input(value),
            store::Message::ActivateSubmit => {
                if let Some(command) = self.store.activate_submit() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryFeatured => {
                if let Some(command) = self.store.retry_featured() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryDetail => {
                for command in self.store.retry_detail() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryWishlist => {
                if let Some(command) = self.store.retry_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::MediaSelect(index) => self.store.media_select(index),
        }
        // After a view change, load images that were dropped to save memory.
        for url in self.store.sync_images() {
            self.backend.send(Command::StoreImage { url });
        }
    }

    fn handle_workshop(&mut self, msg: workshop::Message) {
        let mut command: Option<Command> = None;
        match msg {
            workshop::Message::SortChosen(sort) => command = self.workshop.choose_sort(sort),
            workshop::Message::SearchChanged(value) => self.workshop.search_changed(value),
            workshop::Message::SearchSubmit => command = self.workshop.begin_search(),
            workshop::Message::SearchClear => command = self.workshop.clear_search(),
            workshop::Message::OpenBrowse => command = self.workshop.open_browse(),
            workshop::Message::OpenSubscribed => command = self.workshop.open_subscribed(),
            workshop::Message::OpenInstalled => command = self.workshop.open_installed(),
            workshop::Message::OpenItem(id) => {
                for extra in self.workshop.open_item(id) {
                    self.backend.send(extra);
                }
            }
            workshop::Message::Back => {
                self.workshop.back();
            }
            workshop::Message::GallerySelect(index) => self.workshop.select_gallery(index),
            workshop::Message::Refresh => {
                for extra in self.workshop.refresh() {
                    self.backend.send(extra);
                }
            }
            workshop::Message::LoadMore => command = self.workshop.load_more(),
            workshop::Message::Subscribe(id) | workshop::Message::Unsubscribe(id) => {
                command = self.workshop.toggle_subscription(id)
            }
            workshop::Message::Download(id) => command = self.workshop.download(id),
            workshop::Message::PauseDownload => command = self.workshop.pause_download(),
            workshop::Message::ResumeDownload => command = self.workshop.resume_download(),
            workshop::Message::CancelDownload => command = self.workshop.cancel_download(),
            workshop::Message::OpenGamePicker => self.workshop.open_game_picker(),
            workshop::Message::ChooseGame(app_id) => {
                let game = self
                    .library
                    .game(app_id)
                    .map(|game| (app_id, game.name.clone()));
                for chosen in self.workshop.choose_game(game) {
                    self.backend.send(chosen);
                }
            }
            workshop::Message::Remove(id) => command = self.workshop.remove(id),
            workshop::Message::OpenUrl(url) => open_browser(&url),
            workshop::Message::RetryList => command = self.workshop.retry_list(),
            workshop::Message::RetrySubscribed => command = self.workshop.retry_subscribed(),
            workshop::Message::RetryDetails(id) => command = self.workshop.retry_details(id),
            workshop::Message::LoadComments(id) => command = self.workshop.load_comments(id),
            workshop::Message::CommentDraftChanged(value) => self.workshop.comment_draft_changed(value),
            workshop::Message::PostComment => command = self.workshop.post_comment(),
            workshop::Message::Vote(id, vote_up) => command = self.workshop.vote(id, vote_up),
            workshop::Message::SubscribeCollection(id) => command = self.workshop.subscribe_collection(id),
        }
        if let Some(command) = command {
            self.backend.send(command);
        }
        // After a view change, load previews that were dropped to save memory.
        for url in self.workshop.sync_images() {
            self.backend.send(Command::StoreImage { url });
        }
    }

    // -- dialogs -----------------------------------------------------------

    fn open_dialog(&mut self, kind: DialogKind) {
        let now = Instant::now();
        if let Some(dialog) = self.dialog.as_mut() {
            if dialog.closing_at.is_none() {
                if dialog.kind != kind {
                    let from = dialog.kind.clone();
                    dialog.kind = kind;
                    dialog.morph = Some(DialogMorph { from, started: now });
                }
                return;
            }
        }
        self.dialog = Some(DialogState { kind, opened_at: now, closing_at: None, morph: None });
    }

    fn close_dialog(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            if dialog.closing_at.is_none() {
                dialog.closing_at = Some(Instant::now());
            }
        }
    }

    fn confirm_install(&mut self, id: AppId) {
        self.close_dialog();
        self.go_nav(NavDestination::Downloads);
        self.backend.send(Command::Install { app_id: id });
    }

    fn confirm_cancel(&mut self, id: AppId) {
        self.close_dialog();
        self.backend.send(Command::CancelDownload { app_id: id });
    }

    fn confirm_uninstall(&mut self, id: AppId) {
        self.close_dialog();
        self.backend.send(Command::Uninstall { app_id: id });
    }

    fn save_dir(&mut self) {
        let value = self.dir_input.trim().to_string();
        self.close_dialog();
        if !value.is_empty() {
            self.backend.send(Command::SetInstallDir(value));
        }
    }

    fn confirm_sign_out(&mut self) {
        self.close_dialog();
        self.backend.send(Command::SignOut);
    }

    // -- profile popup / snackbar -------------------------------------------

    fn toggle_profile(&mut self) {
        let now = Instant::now();
        match &mut self.profile {
            None => self.profile = Some(ProfileState { opened_at: now, closing_at: None }),
            Some(profile) if profile.closing_at.is_some() => {
                profile.opened_at = now;
                profile.closing_at = None;
            }
            Some(profile) => profile.closing_at = Some(now),
        }
    }

    fn close_profile(&mut self) {
        if let Some(profile) = &mut self.profile {
            if profile.closing_at.is_none() {
                profile.closing_at = Some(Instant::now());
            }
        }
    }

    fn show_snack(&mut self, message: impl Into<String>, action: Option<(String, SnackAction)>) {
        self.snack = Some(Snack { message: message.into(), action, shown_at: Instant::now(), closing_at: None });
    }

    fn run_snack_action(&mut self) {
        let Some(snack) = self.snack.take() else {
            return;
        };
        if let Some((_, SnackAction::PlayCompleted(id))) = snack.action {
            self.library.update(library::Message::GameSelected(id));
            self.go_nav(NavDestination::Library);
            self.backend.send(Command::Launch { app_id: id });
        }
    }

    /// Switches to the Big Picture shell and puts the window into
    /// borderless fullscreen (a mode toggle on the existing window, not a
    /// second window).
    fn enter_big_picture(&mut self) -> Task<Message> {
        if self.profile.is_some() {
            self.close_profile();
        }
        self.notifications_open = false;
        self.screen = ScreenKind::BigPicture;
        self.big_picture.clamp(self.library.games().len());
        match self.window_id {
            Some(id) => iced::window::set_mode(id, iced::window::Mode::Fullscreen),
            None => Task::none(),
        }
    }

    fn exit_big_picture(&mut self) -> Task<Message> {
        self.screen = ScreenKind::Main;
        match self.window_id {
            Some(id) => iced::window::set_mode(id, iced::window::Mode::Windowed),
            None => Task::none(),
        }
    }

    /// A virtual UI action from either the keyboard or a gamepad (see
    /// `screens::big_picture`): move focus, launch the focused game, or
    /// leave Big Picture.
    fn handle_big_picture_action(&mut self, action: big_picture::UiAction) -> Task<Message> {
        use big_picture::UiAction;
        match action {
            UiAction::Left | UiAction::Right => {
                self.big_picture.mov(action, self.library.games().len());
                Task::none()
            }
            // Reserved for a second row (Store, Recently played) later.
            UiAction::Up | UiAction::Down => Task::none(),
            UiAction::Accept => {
                if let Some(game) = self.library.games().get(self.big_picture.selected()) {
                    let id = game.app_id;
                    self.primary_action(id);
                }
                Task::none()
            }
            UiAction::Back | UiAction::Menu => self.exit_big_picture(),
        }
    }

    fn go_nav(&mut self, dest: NavDestination) {
        if self.profile.is_some() {
            self.close_profile();
        }
        self.notifications_open = false;
        if self.nav == dest {
            return;
        }
        self.view_transition = Some(ViewTransition { started: Instant::now() });
        self.nav = dest;
        if dest == NavDestination::Screenshots {
            match self.screenshots.game {
                Some(app_id) => {
                    self.screenshots.loading = true;
                    self.backend.send(Command::ScreenshotsList { app_id });
                }
                None => self.refresh_overview_on_enter(),
            }
        }
        if dest == NavDestination::Store {
            for command in self.store.ensure_loaded() {
                self.backend.send(command);
            }
        }
        if dest == NavDestination::Workshop && self.workshop.has_game() {
            // The Workshop keeps its own game choice. Go back to the game list
            // with the "Games" button.
            if let Some((app_id, name)) = self.workshop.chosen_game() {
                for command in self.workshop.ensure_loaded(Some((app_id, name))) {
                    self.backend.send(command);
                }
            }
        }
    }

    // -- view --------------------------------------------------------------

    pub fn view(&self) -> Element<'_, Message> {
        let tokens = self.tokens();
        let now = Instant::now();
        let subtitle = if self.booted && self.screen == ScreenKind::Main { Some(self.nav.label()) } else { None };
        let bar = title_bar::title_bar(subtitle, self.maximized, tokens).map(Message::TitleBar);

        let body: Element<'_, Message> = if self.booted {
            self.body_with_transition(tokens, now)
        } else {
            container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
                .into()
        };

        // Big Picture is full-bleed: no custom title bar over a fullscreen
        // console-style shell (Back/Menu, not the window buttons, leave it).
        let base = if self.screen == ScreenKind::BigPicture {
            container(body).width(Length::Fill).height(Length::Fill).style(theme::surface::base)
        } else {
            container(column![bar, container(body).width(Length::Fill).height(Length::Fill)].height(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
        };

        let mut layers: Vec<Element<'_, Message>> = vec![base.into()];
        if self.notifications_open && self.screen == ScreenKind::Main {
            layers.push(self.notifications_panel(tokens, now));
        }
        if let Some(dialog) = self.dialog_element(tokens, now) {
            layers.push(dialog);
        }
        if let Some(snack) = self.snackbar_element(now) {
            layers.push(snack);
        }
        if layers.len() == 1 {
            layers.remove(0)
        } else {
            stack(layers).width(Length::Fill).height(Length::Fill).into()
        }
    }

    /// The notification panel that drops down from the top right corner.
    fn notifications_panel(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let mut header: Vec<Element<'_, Message>> = vec![
            text("Notifications")
                .size(16)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .into(),
            theme::space(Length::Fill, Length::Shrink).into(),
        ];
        if !self.notifications.is_empty() {
            header.push(
                AnimatedButton::new(text("Clear all").size(12))
                    .padding(theme::padding4(5.0, 10.0, 5.0, 10.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::NotificationsClear(None))
                    .style(theme::button_style::text(tokens))
                    .into(),
            );
        }
        header.push(
            AnimatedButton::new(text("Close").size(12))
                .padding(theme::padding4(5.0, 10.0, 5.0, 10.0))
                .clip_radius(theme::PILL)
                .on_press(Message::NotificationsToggle)
                .style(theme::button_style::tonal(tokens))
                .into(),
        );
        let mut list: Vec<Element<'_, Message>> = Vec::new();
        if self.notifications.is_empty() {
            list.push(
                text("No notifications yet.")
                    .size(13)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .into(),
            );
        }
        for item in &self.notifications {
            let (glyph, color) = match item.kind {
                NotificationKind::FriendOnline => (icons::FRIENDS, theme::SUCCESS),
                NotificationKind::Achievement => (icons::TROPHY, theme::hex(0xffd166)),
                NotificationKind::DownloadDone => (icons::DOWNLOADS, tokens.primary()),
                NotificationKind::GameUpdate => (icons::SYNC, theme::hex(0xffd166)),
                NotificationKind::ChatMessage | NotificationKind::GroupMessage => (icons::SEND, tokens.primary()),
            };
            let dot = if item.read {
                iced::Color::TRANSPARENT
            } else {
                tokens.primary()
            };
            let remove_btn = AnimatedButton::new(text("×").size(14))
                .padding(theme::padding4(2.0, 8.0, 2.0, 8.0))
                .clip_radius(theme::PILL)
                .on_press(Message::NotificationsClear(Some(item.id)))
                .style(theme::button_style::text(tokens));
            list.push(
                container(
                    row![
                        icon(glyph, 17.0, move |_| color),
                        column![
                            text(item.title.clone()).size(13).font(iced::Font {
                                weight: iced::font::Weight::Medium,
                                ..iced::Font::DEFAULT
                            }),
                            text(item.body.clone())
                                .size(11)
                                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        container(theme::space(Length::Fixed(7.0), Length::Fixed(7.0))).style(move |_t: &Theme| container::Style {
                            background: Some(iced::Background::Color(dot)),
                            border: iced::Border { radius: 4.0.into(), ..iced::Border::default() },
                            ..container::Style::default()
                        }),
                        remove_btn,
                    ]
                    .spacing(9)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .padding(theme::padding4(8.0, 8.0, 8.0, 8.0))
                .style(theme::surface::low)
                .into(),
            );
        }
        let body = scrollable(column(list).spacing(6).width(Length::Fill))
            .height(Length::Fixed(360.0))
            .width(Length::Fill)
            .style(theme::scrollable_style);
        let t = motion::eased(self.notifications_opened_at, SNACK_IN, Curve::EmphDecel, now).clamp(0.0, 1.0);
        let panel = container(
            column![row(header).spacing(6).align_y(Alignment::Center).width(Length::Fill), body]
                .spacing(10)
                .width(Length::Fill),
        )
        .width(Length::Fixed(380.0))
        .padding(theme::padding4(16.0, 16.0, 16.0, 16.0))
        .style(move |_t| theme::surface::popover(t));
        // Clicks on the panel stay inside; a click beside it closes it.
        let panel = mouse_area(panel).on_press(Message::NotificationsNoop);
        let animated = Zoom::new(panel)
            .scale(0.97 + 0.03 * t)
            .shift(0.0, -10.0 * (1.0 - t))
            .fade(t, theme::SURFACE)
            .overlay_radius(16.0)
            .clip_pad(80.0);
        let sheet = container(animated)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Start)
            .padding(theme::padding4(64.0, 16.0, 16.0, 16.0));
        let scrim = mouse_area(
            container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::NotificationsToggle);
        stack![scrim, sheet].width(Length::Fill).height(Length::Fill).into()
    }

    fn body_with_transition(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let target: Element<'_, Message> = match self.screen {
            ScreenKind::Login => self.render_login(tokens),
            ScreenKind::Main => self.render_main(tokens, now),
            // No transition is ever started for this switch, so the
            // instant-return path below always takes over - no fade.
            ScreenKind::BigPicture => big_picture::view(&self.big_picture, &self.library, tokens).map(Message::BigPicture),
        };
        let Some(transition) = &self.transition else {
            return target;
        };
        let elapsed = now.saturating_duration_since(transition.started);
        if elapsed >= VIEW_TOTAL {
            return target;
        }
        let bg = theme::SURFACE;
        if self.screen == ScreenKind::Main {
            // Signing in: the connecting card fades out while the main view
            // fades in (both are stable, non-scrolling snapshots).
            let in_p = view_in_progress(transition.started, now);
            let under = Zoom::new(target).scale(0.92 + 0.08 * in_p).fade(in_p, bg);
            if elapsed < VIEW_OUT {
                let q = motion::progress(transition.started, VIEW_OUT, now);
                let old = self.render_login(tokens);
                let over = Zoom::new(old).fade(1.0 - q, bg);
                stack![under, over].width(Length::Fill).height(Length::Fill).into()
            } else {
                under.into()
            }
        } else {
            // Signing out: fade the login screen in; don't re-render the old
            // main view (its freshly built tree would flash wrong scroll
            // positions for a few frames).
            let p = motion::eased(transition.started, VIEW_IN, Curve::EmphDecel, now).clamp(0.0, 1.0);
            Zoom::new(target).scale(0.96 + 0.04 * p).fade(p, bg).into()
        }
    }

    fn render_login(&self, tokens: Tokens) -> Element<'_, Message> {
        match &self.login {
            Some(state) => container(state.view(tokens).map(Message::Login))
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            None => container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
                .into(),
        }
    }

    fn render_main(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let Some(account) = &self.account else {
            return container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
                .into();
        };
        let sidebar = self.sidebar(tokens, now);
        let content = self.content_area(account, tokens, now);
        row![sidebar, content].width(Length::Fill).height(Length::Fill).into()
    }

    fn content_area<'a>(&'a self, account: &'a Account, tokens: Tokens, now: Instant) -> Element<'a, Message> {
        let new_content = self.nav_content(account, self.nav, tokens, now);
        let Some(vt) = &self.view_transition else {
            return container(new_content).width(Length::Fill).height(Length::Fill).into();
        };
        let elapsed = now.saturating_duration_since(vt.started);
        if elapsed >= VIEW_NAV {
            return container(new_content).width(Length::Fill).height(Length::Fill).into();
        }
        // Only the incoming page is animated (fade + tiny scale from the
        // background). Re-rendering the outgoing page on top flashed it for
        // a moment with a reset scroll position, so it is left out.
        let p = motion::eased(vt.started, VIEW_NAV, Curve::EmphDecel, now).clamp(0.0, 1.0);
        let incoming = Zoom::new(new_content)
            .scale(0.97 + 0.03 * p)
            .fade(p, theme::SURFACE);
        container(incoming).width(Length::Fill).height(Length::Fill).into()
    }

    fn nav_content<'a>(
        &'a self,
        account: &'a Account,
        nav: NavDestination,
        tokens: Tokens,
        now: Instant,
    ) -> Element<'a, Message> {
        match nav {
            NavDestination::Library => self
                .library
                .view(tokens, now, &self.achievements)
                .map(Message::Library),
            NavDestination::Store => store::view(&self.store, &self.library, tokens).map(Message::Store),
            NavDestination::Workshop => workshop::view(&self.workshop, &self.library, tokens).map(Message::Workshop),
            NavDestination::Friends => friends::view(&self.friends, tokens).map(Message::Friends),
            NavDestination::Screenshots => screenshots::view(&self.screenshots, &self.library, tokens).map(Message::Screenshots),
            NavDestination::Downloads => downloads::view(&self.library, tokens).map(Message::Downloads),
            NavDestination::Settings => {
                settings::view(
                    account,
                    self.remember_me,
                    self.accent,
                    self.speed_limit,
                    self.speed_schedule,
                    &self.install_dir,
                    self.minimize_to_tray,
                    self.start_with_windows,
                    self.developer_mode,
                    &self.update,
                    tokens,
                )
                .map(Message::Settings)
            }
        }
    }

    fn sidebar(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let mut nav_items: Vec<Element<'_, Message>> = Vec::new();
        let download_count = self.library.downloading_count();
        for dest in NavDestination::ALL {
            let active = dest == self.nav;
            let icon_color: iced::Color = if active { tokens.primary() } else { theme::ON_SURFACE_VARIANT };
            let mut content: Vec<Element<'_, Message>> = vec![
                icon(dest.icon(), 19.0, move |_| icon_color).into(),
                text(dest.label())
                    .size(14)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                    .into(),
            ];
            let count = match dest {
                NavDestination::Downloads => download_count,
                NavDestination::Friends => self.friends.snapshot.unread_total as usize,
                _ => 0,
            };
            if count > 0 {
                content.push(theme::space(Length::Fill, Length::Shrink).into());
                content.push(badge(count, tokens));
            }
            nav_items.push(
                AnimatedButton::new(row(content).spacing(14).align_y(Alignment::Center).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(14.0, 16.0, 14.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::NavSelected(dest))
                    .style(theme::button_style::nav_rail(active, tokens))
                    .into(),
            );
        }

        // User chip: avatar + name + live status ("Playing ..." while running).
        let (initial, name) = match &self.account {
            Some(account) => (account.initial(), account.persona_name.clone()),
            None => ("?".to_string(), String::new()),
        };
        let (status_text, status_color, dot_presence) = match self.library.playing() {
            Some(game) => (format!("Playing {}", game.name), theme::SUCCESS, self.presence),
            None => (self.presence.label().to_string(), theme::ON_SURFACE_VARIANT, self.presence),
        };
        let chip = AnimatedButton::new(
            row![
                avatar::avatar::<Message>(&initial, 34.0, dot_presence, tokens),
                column![
                    text(name)
                        .size(13)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    text(status_text)
                        .size(11)
                        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(status_color) }),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding(theme::padding4(8.0, 10.0, 8.0, 10.0))
        .clip_radius(16.0)
        .on_press(Message::ProfileToggle)
        .style(move |_t, _status| iced::widget::button::Style {
            background: Some(iced::Background::Color(theme::SURFACE_CONTAINER)),
            text_color: theme::ON_SURFACE,
            border: iced::Border { color: theme::OUTLINE_VARIANT, width: 1.0, radius: 16.0.into() },
            ..iced::widget::button::Style::default()
        });

        // Notification bell with the unread count, just above the profile chip.
        let unread = self.notifications.iter().filter(|item| !item.read).count();
        let bell_active = self.notifications_open;
        let bell_color: iced::Color = if bell_active { tokens.primary() } else { theme::ON_SURFACE_VARIANT };
        let mut bell_content: Vec<Element<'_, Message>> = vec![
            icon(icons::BELL, 19.0, move |_| bell_color).into(),
            text("Notifications")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .into(),
        ];
        if unread > 0 {
            bell_content.push(theme::space(Length::Fill, Length::Shrink).into());
            bell_content.push(badge(unread, tokens));
        }
        let bell = AnimatedButton::new(row(bell_content).spacing(14).align_y(Alignment::Center).width(Length::Fill))
            .width(Length::Fill)
            .padding(theme::padding4(14.0, 16.0, 14.0, 16.0))
            .clip_radius(theme::PILL)
            .on_press(Message::NotificationsToggle)
            .style(theme::button_style::nav_rail(bell_active, tokens));

        // Full-screen, controller-friendly library shell - a mode toggle,
        // not a nav destination, so it sits with the bell rather than in
        // `nav_items`.
        let big_picture_content: Vec<Element<'_, Message>> = vec![
            icon(icons::GAMEPAD, 19.0, move |_| theme::ON_SURFACE_VARIANT).into(),
            text("Big Picture")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .into(),
        ];
        let big_picture_btn = AnimatedButton::new(
            row(big_picture_content)
                .spacing(14)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding(theme::padding4(14.0, 16.0, 14.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(Message::BigPictureEnter)
        .style(theme::button_style::nav_rail(false, tokens));

        let base = column![
            column(nav_items).spacing(4),
            theme::space(Length::Shrink, Length::Fill),
            big_picture_btn,
            bell,
            chip
        ]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(16.0, 12.0, 12.0, 12.0));

        let mut layers: Vec<Element<'_, Message>> = vec![base.into()];
        if let Some(profile) = &self.profile {
            let t: f32 = match profile.closing_at {
                None => motion::eased(profile.opened_at, SNACK_IN, Curve::EmphDecel, now).clamp(0.0, 1.0),
                Some(closing_at) => {
                    1.0 - motion::eased(closing_at, SNACK_OUT, Curve::EmphAccel, now).clamp(0.0, 1.0)
                }
            };
            let popup = self.profile_popup(tokens, t);
            // Fades/scales in from the sidebar colour with a rounded overlay
            // and a shadow that grows with the reveal, so no square clip or
            // cut-off shadow shows up during the animation.
            let animated = Zoom::new(popup)
                .scale(0.97 + 0.03 * t)
                .shift(0.0, 8.0 * (1.0 - t))
                .fade(t, theme::SURFACE_LOW)
                .overlay_radius(16.0)
                .clip_pad(90.0);
            let overlay = container(animated)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Start)
                .align_y(Alignment::End)
                .padding(iced::Padding::new(0.0).left(12.0).right(12.0).bottom(76.0));
            layers.push(overlay.into());
        }

        container(stack(layers).width(Length::Fill).height(Length::Fill))
            .width(Length::Fixed(236.0))
            .height(Length::Fill)
            .style(theme::surface::low)
            .into()
    }

    fn profile_popup(&self, tokens: Tokens, reveal: f32) -> Element<'_, Message> {
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for presence in Presence::SELECTABLE {
            let selected = presence == self.presence;
            let dot_color = presence.color();
            // The check stays in the tree and springs in when this presence
            // becomes the selected one.
            let content: Vec<Element<'_, Message>> = vec![
                game_tile::dot(dot_color, 9.0),
                text(presence.label())
                    .size(13)
                    .style(move |_t: &Theme| iced::widget::text::Style {
                        color: Some(if selected { theme::ON_SURFACE } else { theme::ON_SURFACE_VARIANT }),
                    })
                    .into(),
                theme::space(Length::Fill, Length::Shrink).into(),
                Pop::new(icon(icons::CHECK, 16.0, move |_| tokens.primary()), selected).into(),
            ];
            rows.push(
                AnimatedButton::new(row(content).spacing(10).align_y(Alignment::Center).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(9.0, 10.0, 9.0, 10.0))
                    .clip_radius(10.0)
                    .on_press(Message::SetPresence(presence))
                    .style(theme::button_style::plain_row(false))
                    .into(),
            );
        }
        rows.push(
            container(container(theme::space(Length::Fill, Length::Fixed(1.0))).style(theme::surface::divider))
                .padding(theme::padding4(6.0, 4.0, 6.0, 4.0))
                .into(),
        );
        rows.push(
            AnimatedButton::new(
                row![
                    icon(icons::SETTINGS, 17.0, theme::color::muted),
                    text("Profile settings").size(13),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(9.0, 10.0, 9.0, 10.0))
            .clip_radius(10.0)
            .on_press(Message::ProfileSettings)
            .style(theme::button_style::plain_row(false))
            .into(),
        );
        rows.push(
            AnimatedButton::new(
                row![
                    icon(icons::LOGOUT, 17.0, |_t| theme::ERROR),
                    text("Sign out").size(13).style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ERROR) }),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(9.0, 10.0, 9.0, 10.0))
            .clip_radius(10.0)
            .on_press(Message::Settings(settings::Message::SignOutRequested))
            .style(theme::button_style::danger)
            .into(),
        );
        container(column(rows).spacing(1).width(Length::Fill))
            .width(Length::Fixed(212.0))
            .padding(8)
            .style(move |_t: &Theme| theme::surface::popover(reveal))
            .into()
    }

    // -- dialog overlay ----------------------------------------------------

    fn dialog_element(&self, tokens: Tokens, now: Instant) -> Option<Element<'_, Message>> {
        let dialog = self.dialog.as_ref()?;
        let (scrim_alpha, inset) = match dialog.closing_at {
            None => {
                let alpha = motion::eased(dialog.opened_at, DIALOG_IN, Curve::EffectsDefault, now).clamp(0.0, 1.0);
                let t = motion::eased(dialog.opened_at, DIALOG_IN, Curve::EmphDecel, now).clamp(0.0, 1.0);
                (alpha, motion::lerp(0.24, 0.0, t))
            }
            Some(closing_at) => {
                let p = motion::progress(closing_at, motion::SCRIM_OUT, now);
                let t = motion::eased(closing_at, DIALOG_OUT, Curve::EmphAccel, now).clamp(0.0, 1.0);
                ((1.0 - p).clamp(0.0, 1.0), motion::lerp(0.0, 0.5, t))
            }
        };

        let scrim_color = iced::Color { a: 0.64 * scrim_alpha, ..iced::Color::BLACK };
        let scrim = mouse_area(
            container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(scrim_color)),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::DialogScrim);

        let body: Element<'_, Message> = match &dialog.morph {
            Some(morph) if dialog.closing_at.is_none() => {
                let p = motion::progress(morph.started, DIALOG_MORPH, now);
                if p >= 1.0 {
                    self.dialog_body(&dialog.kind, tokens)
                } else {
                    let from = self.dialog_body(&morph.from, tokens);
                    let to = self.dialog_body(&dialog.kind, tokens);
                    Morph::new(from, to, p, theme::DIALOG_BG).into()
                }
            }
            _ => self.dialog_body(&dialog.kind, tokens),
        };
        // The padded body is revealed by changing its layout height, while
        // the outer card keeps its rounded surface and shadow around it.
        let padded = container(body).width(Length::Fill).padding(24);
        let revealed = Reveal::new(padded).inset(inset);
        let dialog_width = match &dialog.kind {
            DialogKind::Properties(_) => 620.0,
            _ => 430.0,
        };
        let card = container(revealed)
            .width(Length::Fixed(dialog_width))
            .style(theme::surface::dialog);
        // Swallow clicks on the dialog body so they don't reach the scrim.
        let card = mouse_area(card).on_press(Message::DialogNoop);
        let centered = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .padding(24);

        Some(stack![scrim, centered].width(Length::Fill).height(Length::Fill).into())
    }

    fn dialog_body(&self, kind: &DialogKind, tokens: Tokens) -> Element<'_, Message> {
        match kind {
            DialogKind::Install(id) => {
                let Some(game) = self.library.game(*id) else {
                    return theme::space(Length::Shrink, Length::Shrink).into();
                };
                let mut rows: Vec<(&'static str, String)> = vec![
                    ("Install folder", self.install_dir.clone()),
                    ("Size", game.size_label.clone()),
                ];
                if !game.depots.is_empty() {
                    rows.push(("Depots", format!("{} · Win 64-bit", game.depots[0].id)));
                }
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    {
                        let fg = tokens.on_primary();
                        AnimatedButton::new(
                            row![icon(icons::DOWNLOADS, 18.0, move |_| fg), text("Install").size(14)]
                                .spacing(8)
                                .align_y(Alignment::Center),
                        )
                        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                        .clip_radius(theme::PILL)
                        .on_press(Message::InstallConfirm(*id))
                        .style(theme::button_style::filled(tokens))
                    },
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    None,
                    format!("Install {}?", game.name),
                    "The game is downloaded and placed in the chosen folder.".into(),
                    rows_block(rows),
                    actions.into(),
                )
            }
            DialogKind::CancelDownload(id) => {
                let name = self.library.game(*id).map(|g| g.name.clone()).unwrap_or_default();
                let updating = self
                    .library
                    .game(*id)
                    .map(|g| matches!(g.status, InstallStatus::Updating { .. }))
                    .unwrap_or(false);
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("No, continue", tokens, Message::DialogClose),
                    error_text_button(if updating { "Stop update" } else { "Cancel" }, Message::CancelConfirm(*id)),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                let (title, paragraph) = if updating {
                    (
                        "Stop the update?",
                        format!("The update of {name} stops. The game stays installed. Start the update again to finish it."),
                    )
                } else {
                    (
                        "Cancel download?",
                        format!("The download of {name} stops and the downloaded files are removed."),
                    )
                };
                dialog_layout(
                    tokens,
                    Some((icons::WARNING, true)),
                    title.into(),
                    paragraph,
                    theme::space(Length::Shrink, Length::Shrink).into(),
                    actions.into(),
                )
            }
            DialogKind::AchievementConfirm => {
                let Some((_app_id, _internal_name, name, unlocked)) = &self.pending_achievement else {
                    return theme::space(Length::Shrink, Length::Shrink).into();
                };
                let (title, paragraph, confirm_label): (&'static str, String, &'static str) = if *unlocked {
                    (
                        "Unlock this achievement?",
                        format!("\u{201c}{name}\u{201d} is unlocked on your Steam account right away. The unlock time is set to now. This changes real Steam data."),
                        "Unlock",
                    )
                } else {
                    (
                        "Lock this achievement?",
                        format!("\u{201c}{name}\u{201d} is locked again on your Steam account right away. The old unlock and its time are gone. This changes real Steam data."),
                        "Lock",
                    )
                };
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    error_text_button(confirm_label, Message::AchievementToggleConfirm),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    Some((icons::WARNING, true)),
                    title.into(),
                    paragraph,
                    theme::space(Length::Shrink, Length::Shrink).into(),
                    actions.into(),
                )
            }
            DialogKind::SignOut => {
                let persona = self
                    .account
                    .as_ref()
                    .map(|a| a.persona_name.clone())
                    .unwrap_or_default();
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    error_text_button("Sign out", Message::SignOutConfirm),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    Some((icons::LOGOUT, false)),
                    "Sign out?".into(),
                    format!("You are signed out as {persona}. After that you must sign in again with your password and Steam Guard."),
                    theme::space(Length::Shrink, Length::Shrink).into(),
                    actions.into(),
                )
            }
            DialogKind::DirEdit => {
                let field = column![
                    text("Path").size(12).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                    text_input("C:\\Games", &self.dir_input)
                        .on_input(Message::DirInputChanged)
                        .on_submit(Message::DirSave)
                        .padding(theme::padding4(13.0, 14.0, 13.0, 14.0))
                        .size(14)
                        .width(Length::Fill)
                        .style(theme::input_style::normal(tokens)),
                ]
                .spacing(6);
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    text_button("Save", tokens, Message::DirSave).style(theme::button_style::filled(tokens)),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    None,
                    "Change install folder".into(),
                    "Choose the folder where games are installed.".into(),
                    field.into(),
                    actions.into(),
                )
            }
            DialogKind::Properties(id) => {
                let Some(game) = self.library.game(*id) else {
                    return theme::space(Length::Shrink, Length::Shrink).into();
                };
                let can_uninstall = game.status.is_installed_or_better();
                let installed = can_uninstall || game.status.is_verifying();
                let busy = self.library.active_download().is_some() || self.library.verifying().is_some();
                let status_text = game_tile::status_label(&game.status);
                let path = match &game.status {
                    InstallStatus::Installed { install_dir, .. } => install_dir.display().to_string(),
                    InstallStatus::Installing { .. }
                    | InstallStatus::Verifying { .. }
                    | InstallStatus::Updating { .. }
                    | InstallStatus::Paused { .. } => self.install_dir.clone(),
                    _ => "—".to_string(),
                };

                let header = column![
                    text(game.name.clone())
                        .size(21)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                        .width(Length::Fill),
                    text("Per-game settings")
                        .size(12)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(2)
                .width(Length::Fill);

                // Material tabs: the selected one uses the secondary color.
                let tabs: Vec<Element<'_, Message>> = PropsTab::ALL
                    .iter()
                    .map(|&tab| {
                        let selected = tab == self.props_tab;
                        AnimatedButton::new(
                            text(tab.label()).size(13).font(iced::Font {
                                weight: iced::font::Weight::Medium,
                                ..iced::Font::DEFAULT
                            }),
                        )
                        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                        .clip_radius(theme::PILL)
                        .on_press(Message::PropsTabSelected(tab))
                        .style(theme::button_style::filter_chip(selected, tokens))
                        .into()
                    })
                    .collect();
                let tab_bar = row(tabs).spacing(6).align_y(Alignment::Center);

                let tab_body: Element<'_, Message> = match self.props_tab {
                    PropsTab::General => self.properties_general(game, status_text, path.clone(), tokens),
                    PropsTab::Files => self.properties_files(*id, game, &path, installed, busy, tokens),
                    PropsTab::Cloud => cloud::view(&self.cloud, game, tokens).map(Message::Cloud),
                    PropsTab::Achievements => achievements::view(&self.achievements, game, self.developer_mode, tokens).map(Message::Achievements),
                };
                // The achievements list gets more room so several rows show
                // at once; the other tabs keep their compact height.
                let body_height = if self.props_tab == PropsTab::Achievements { 340.0 } else { 300.0 };
                let body_scroll = scrollable(
                    container(tab_body)
                        .width(Length::Fill)
                        .padding(theme::padding4(4.0, 18.0, 8.0, 0.0)),
                )
                .width(Length::Fill)
                .height(Length::Fixed(body_height))
                .style(theme::scrollable_style);

                let mut action_children: Vec<Element<'_, Message>> = Vec::new();
                if can_uninstall {
                    action_children.push(error_text_button("Uninstall", Message::UninstallAsk(*id)).into());
                }
                action_children.push(theme::space(Length::Fill, Length::Shrink).into());
                action_children.push(text_button("Close", tokens, Message::DialogClose).into());
                let actions = row(action_children).spacing(6).align_y(Alignment::Center).width(Length::Fill);

                column![
                    header,
                    container(tab_bar).padding(theme::padding4(10.0, 0.0, 8.0, 0.0)),
                    body_scroll,
                    container(actions).padding(theme::padding4(10.0, 0.0, 0.0, 0.0)),
                ]
                .spacing(0)
                .width(Length::Fill)
                .into()
            }
            DialogKind::Uninstall(id) => {
                let name = self.library.game(*id).map(|g| g.name.clone()).unwrap_or_default();
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    {
                        let fg = theme::ON_ERROR_CONTAINER;
                        AnimatedButton::new(text("Uninstall").size(14))
                            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                            .clip_radius(theme::PILL)
                            .on_press(Message::UninstallConfirm(*id))
                            .style(move |_t, _s| iced::widget::button::Style {
                                background: Some(iced::Background::Color(theme::ERROR_CONTAINER)),
                                text_color: fg,
                                border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
                                ..iced::widget::button::Style::default()
                            })
                    },
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    Some((icons::TRASH, true)),
                    format!("Uninstall {name}?"),
                    "The game is removed from your disk. Your progress and settings are kept.".into(),
                    theme::space(Length::Shrink, Length::Shrink).into(),
                    actions.into(),
                )
            }
        }
    }

    // -- per-game settings tabs ----------------------------------------------

    /// General tab: facts about the game and its launch options.
    fn properties_general<'a>(
        &'a self,
        game: &'a Game,
        status_text: String,
        path: String,
        tokens: Tokens,
    ) -> Element<'a, Message> {
        let mut rows: Vec<(&'static str, String)> = vec![
            ("Status", status_text),
            ("App ID", game.app_id.0.to_string()),
        ];
        if !game.developer.is_empty() {
            rows.push(("Developer", game.developer.clone()));
        }
        if !game.genre.is_empty() {
            rows.push(("Genre", game.genre.clone()));
        }
        rows.push(("Size", game.size_label.clone()));
        rows.push(("Playtime", game.playtime.clone()));
        rows.push(("Install folder", path));

        let save = AnimatedButton::new(text("Save").size(13))
            .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
            .clip_radius(theme::PILL)
            .on_press(Message::LaunchOptionsSave)
            .style(theme::button_style::tonal(tokens));
        let launch = column![
            text("Launch options")
                .size(13)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Extra arguments passed to the game when it starts, like Steam's launch options. Example: -windowed")
                .size(11)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            container(
                row![
                    text_input("For example -windowed", &self.launch_input)
                        .on_input(Message::LaunchOptionsChanged)
                        .on_submit(Message::LaunchOptionsSave)
                        .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                        .size(13)
                        .width(Length::Fill)
                        .style(theme::input_style::normal(tokens)),
                    save,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(8.0, 0.0, 2.0, 0.0)),
        ]
        .spacing(3)
        .width(Length::Fill);

        column![
            rows_block(rows),
            container(launch).padding(theme::padding4(12.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(0)
        .width(Length::Fill)
        .into()
    }

    /// Local files tab: install folder and a file check.
    fn properties_files<'a>(
        &'a self,
        id: AppId,
        game: &'a Game,
        path: &str,
        installed: bool,
        busy: bool,
        tokens: Tokens,
    ) -> Element<'a, Message> {
        let mut rows: Vec<(&'static str, String)> = vec![
            ("Install folder", path.to_string()),
            ("Size", game.size_label.clone()),
        ];
        if !game.depots.is_empty() {
            let ids: Vec<String> = game.depots.iter().map(|d| d.id.to_string()).collect();
            rows.push(("Depots", ids.join(", ")));
        }

        let has_folder = path != "—";
        let open_ink = if has_folder { tokens.on_secondary_container() } else { theme::OUTLINE };
        let open_folder_button = AnimatedButton::new(
            row![icon(icons::FOLDER, 16.0, move |_| open_ink), text("Open folder").size(13)]
                .spacing(7)
                .align_y(Alignment::Center),
        )
        .padding(theme::padding4(8.0, 16.0, 8.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(has_folder.then(|| Message::OpenFolder(path.to_string())))
        .disabled(!has_folder)
        .style(theme::button_style::tonal(tokens));

        let checking = match &game.status {
            InstallStatus::Verifying { progress } => Some(progress),
            _ => None,
        };
        let verify_enabled = installed && !busy && checking.is_none();
        let verify_ink = if verify_enabled { tokens.on_secondary_container() } else { theme::OUTLINE };
        let verify = AnimatedButton::new(
            row![icon(icons::CHECK, 16.0, move |_| verify_ink), text("Verify files").size(13)]
                .spacing(7)
                .align_y(Alignment::Center),
        )
        .padding(theme::padding4(8.0, 16.0, 8.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(verify_enabled.then_some(Message::VerifyRequested(id)))
        .disabled(!verify_enabled)
        .style(theme::button_style::tonal(tokens));

        let action_button: Element<'_, Message> = if checking.is_some() {
            AnimatedButton::new(
                row![icon(icons::CLOSE, 16.0, |_| theme::ERROR), text("Cancel check").size(13)]
                    .spacing(7)
                    .align_y(Alignment::Center),
            )
            .padding(theme::padding4(8.0, 16.0, 8.0, 14.0))
            .clip_radius(theme::PILL)
            .on_press(Message::VerifyCancel(id))
            .style(theme::button_style::outlined_danger)
            .into()
        } else {
            verify.into()
        };

        let note = if installed {
            "Verify files checks every game file and downloads broken or missing files again. Your saves and settings stay."
        } else {
            "Verify files works for installed games only."
        };

        let mut tool_children: Vec<Element<'_, Message>> = Vec::new();
        if let Some(progress) = checking {
            let pct = progress.percent_floor();
            let line = if progress.bytes_total == 0 {
                "Asking Steam for the file list…".to_string()
            } else {
                format!(
                    "{} of {} checked",
                    fmt_bytes_mb(progress.bytes_done),
                    fmt_bytes_mb(progress.bytes_total)
                )
            };
            let pct_text = format!("{pct}%");
            let pct_color = tokens.primary();
            tool_children.push(
                container(
                    column![
                        row![
                            text("Checking files")
                                .size(13)
                                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                            theme::space(Length::Fill, Length::Shrink),
                            text(pct_text)
                                .size(14)
                                .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT })
                                .style(move |_t: &Theme| iced::widget::text::Style { color: Some(pct_color) }),
                        ]
                        .align_y(Alignment::Center),
                        progress_bar(0.0..=1.0, progress.fraction())
                            .girth(Length::Fixed(6.0))
                            .length(Length::Fill)
                            .style(theme::progress_style(tokens)),
                        text(line)
                            .size(12)
                            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                    ]
                    .spacing(8),
                )
                .width(Length::Fill)
                .padding(theme::padding4(12.0, 14.0, 12.0, 14.0))
                .style(theme::surface::row)
                .into(),
            );
        }
        tool_children.push(row![open_folder_button, action_button].spacing(8).align_y(Alignment::Center).into());
        tool_children.push(
            container(
                text(note)
                    .size(11)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .width(Length::Fill)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            )
            .padding(theme::padding4(8.0, 0.0, 2.0, 0.0))
            .into(),
        );
        let tools = column(tool_children).spacing(10).width(Length::Fill);

        column![
            rows_block(rows),
            container(tools).padding(theme::padding4(12.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(0)
        .width(Length::Fill)
        .into()
    }

    // -- snackbar ------------------------------------------------------------

    fn snackbar_element(&self, now: Instant) -> Option<Element<'_, Message>> {
        let snack = self.snack.as_ref()?;
        let reveal = match snack.closing_at {
            None => motion::eased(snack.shown_at, SNACK_IN, Curve::EmphDecel, now).clamp(0.0, 1.0),
            Some(closing_at) => 1.0 - motion::eased(closing_at, SNACK_OUT, Curve::EmphAccel, now).clamp(0.0, 1.0),
        };
        let mut content: Vec<Element<'_, Message>> = vec![
            text(snack.message.clone())
                .size(13)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::INVERSE_ON_SURFACE) })
                .into(),
        ];
        if let Some((label, _)) = &snack.action {
            let action = AnimatedButton::new(
                text(label.clone())
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT })
                    .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::INVERSE_PRIMARY) }),
            )
            .padding(theme::padding4(4.0, 8.0, 4.0, 8.0))
            .clip_radius(8.0)
            .on_press(Message::SnackAction)
            .style(|_t, _s| iced::widget::button::Style {
                background: None,
                text_color: theme::INVERSE_PRIMARY,
                border: iced::Border { radius: 8.0.into(), ..iced::Border::default() },
                ..iced::widget::button::Style::default()
            });
            content.push(action.into());
        }
        let bar = container(row(content).spacing(14).align_y(Alignment::Center))
            .max_width(580.0)
            .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
            .style(theme::surface::snackbar);
        // Slides in from below the window edge (and back out), so the rounded
        // bar and its shadow are never cut by a rectangular clip.
        let animated = Zoom::new(bar).shift(0.0, 110.0 * (1.0 - reveal)).clip_pad(160.0);
        Some(
            container(animated)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::End)
                .padding(theme::padding4(0.0, 0.0, 22.0, 0.0))
                .into(),
        )
    }
}

/// Open an http(s) link in the default browser.
fn open_browser(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    if url.chars().any(char::is_control) {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        // `rundll32` gets the URL as one argument, with no shell in between,
        // so an `&` or `|` in a link cannot start another command.
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Open a folder in the system file manager (Explorer on Windows).
fn open_folder(path: &str) {
    let path = std::path::PathBuf::from(path);
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Open one file in the default program for its type (an image viewer).
fn open_file(path: &str) {
    if path.chars().any(char::is_control) {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        // No shell in between, so characters like `&` in the path cannot
        // start another command.
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", path])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

fn view_in_progress(started: Instant, now: Instant) -> f32 {
    let elapsed = now.saturating_duration_since(started);
    if elapsed <= VIEW_DELAY {
        return 0.0;
    }
    motion::eased(started + VIEW_DELAY, VIEW_IN, Curve::EmphDecel, now).clamp(0.0, 1.0)
}

/// Arrow keys / Enter / Escape drive the same virtual actions a gamepad's
/// D-pad does (see `screens::big_picture`), so Big Picture works without a
/// controller plugged in.
fn big_picture_key_action(key: &iced::keyboard::Key) -> Option<big_picture::UiAction> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;
    match key {
        Key::Named(Named::ArrowUp) => Some(big_picture::UiAction::Up),
        Key::Named(Named::ArrowDown) => Some(big_picture::UiAction::Down),
        Key::Named(Named::ArrowLeft) => Some(big_picture::UiAction::Left),
        Key::Named(Named::ArrowRight) => Some(big_picture::UiAction::Right),
        Key::Named(Named::Enter) => Some(big_picture::UiAction::Accept),
        Key::Named(Named::Escape) => Some(big_picture::UiAction::Back),
        _ => None,
    }
}

/// The Xbox-style face/D-pad layout gilrs normalizes every pad to.
fn gamepad_button_action(button: gilrs::Button) -> Option<big_picture::UiAction> {
    use gilrs::Button;
    match button {
        Button::DPadUp => Some(big_picture::UiAction::Up),
        Button::DPadDown => Some(big_picture::UiAction::Down),
        Button::DPadLeft => Some(big_picture::UiAction::Left),
        Button::DPadRight => Some(big_picture::UiAction::Right),
        Button::South => Some(big_picture::UiAction::Accept),
        Button::East => Some(big_picture::UiAction::Back),
        Button::Start => Some(big_picture::UiAction::Menu),
        _ => None,
    }
}

fn badge<'a>(count: usize, tokens: Tokens) -> Element<'a, Message> {
    container(
        text(count.to_string())
            .size(11)
            .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(tokens.on_primary()) }),
    )
    .padding(theme::padding4(3.0, 7.0, 3.0, 7.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(iced::Background::Color(tokens.primary())),
        border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn text_button<'a>(label: &'static str, tokens: Tokens, message: Message) -> AnimatedButton<'a, Message> {
    AnimatedButton::new(text(label).size(14))
        .padding(theme::padding4(10.0, 14.0, 10.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(theme::button_style::text(tokens))
}

fn error_text_button<'a>(label: &'static str, message: Message) -> AnimatedButton<'a, Message> {
    AnimatedButton::new(
        text(label)
            .size(14)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
    )
    .padding(theme::padding4(10.0, 14.0, 10.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(message)
    .style(theme::button_style::danger)
}

fn dialog_icon<'a>(bytes: &'static [u8], error: bool, tokens: Tokens) -> Element<'a, Message> {
    let (bg, fg) = if error {
        (theme::with_alpha(theme::ERROR, 0.14), theme::ERROR)
    } else {
        (tokens.secondary_container(), tokens.on_secondary_container())
    };
    container(icon(bytes, 24.0, move |_| fg))
        .width(Length::Fixed(48.0))
        .height(Length::Fixed(48.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(iced::Background::Color(bg)),
            border: iced::Border { radius: 24.0.into(), ..iced::Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn dialog_layout<'a>(
    tokens: Tokens,
    icon_spec: Option<(&'static [u8], bool)>,
    title: String,
    paragraph: String,
    extra: Element<'a, Message>,
    actions: Element<'a, Message>,
) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if let Some((bytes, error)) = icon_spec {
        children.push(container(dialog_icon(bytes, error, tokens)).padding(theme::padding4(0.0, 0.0, 14.0, 0.0)).into());
    }
    children.push(
        text(title)
            .size(22)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .width(Length::Fill)
            .into(),
    );
    children.push(
        text(paragraph)
            .size(14)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .width(Length::Fill)
            .into(),
    );
    children.push(container(extra).padding(theme::padding4(4.0, 0.0, 0.0, 0.0)).into());
    children.push(container(actions).padding(theme::padding4(16.0, 0.0, 0.0, 0.0)).into());
    column(children).spacing(8).width(Length::Fill).into()
}

fn rows_block<'a>(rows: Vec<(&'static str, String)>) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    for (i, (label, value)) in rows.into_iter().enumerate() {
        if i > 0 {
            children.push(
                container(theme::space(Length::Fill, Length::Fixed(1.0)))
                    .width(Length::Fill)
                    .style(theme::surface::divider)
                    .into(),
            );
        }
        children.push(
            container(
                row![
                    text(label).size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                    theme::space(Length::Shrink, Length::Shrink),
                    text(value)
                        .size(13)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                        .width(Length::Fill)
                        .align_x(Alignment::End),
                ]
                .spacing(18)
                .align_y(Alignment::Start),
            )
            .width(Length::Fill)
            .padding(theme::padding4(9.0, 0.0, 9.0, 0.0))
            .into(),
        );
    }
    column(children).spacing(0).width(Length::Fill).into()
}
