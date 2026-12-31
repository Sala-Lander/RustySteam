use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use iced::widget::{container, mouse_area, progress_bar, row, scrollable, stack, text, text_input};
use iced::{Alignment, Element, Length, Subscription, Task, Theme};

use crate::backend::{self, Bridge};
use crate::data::model::{
    fmt_bytes_mb, fmt_disk_bytes, Account, AppId, Game, InstallStatus, Notification, NotificationKind, PlayerPresence,
    SpeedSchedule,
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

mod actions;
mod big_picture_ui;
mod dialogs;
mod gamepad;
mod handlers;
mod screen_handlers;
mod views;

use views::*;

pub const VIEW_TOTAL: Duration = Duration::from_millis(390);

fn presence_from_model(presence: PlayerPresence) -> Presence {
    match presence {
        PlayerPresence::Online => Presence::Online,
        PlayerPresence::Away => Presence::Away,
        PlayerPresence::DoNotDisturb => Presence::DoNotDisturb,
        PlayerPresence::Invisible => Presence::Invisible,
    }
}

fn presence_to_model(presence: Presence) -> PlayerPresence {
    match presence {
        Presence::Away => PlayerPresence::Away,
        Presence::DoNotDisturb => PlayerPresence::DoNotDisturb,
        Presence::Invisible => PlayerPresence::Invisible,
        Presence::Online | Presence::Offline | Presence::None => PlayerPresence::Online,
    }
}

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

    DevConfirm,
    Properties(AppId),
    Uninstall(AppId),
    AchievementConfirm,
}

struct DialogState {
    kind: DialogKind,
    opened_at: Instant,
    closing_at: Option<Instant>,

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

    store: store::State,

    workshop: workshop::State,

    screenshots: screenshots::State,

    notifications: Vec<Notification>,
    notifications_open: bool,
    notifications_opened_at: Instant,

    speed_schedule: SpeedSchedule,

    ach_requested: Option<AppId>,

    steam_link_checked: Option<AppId>,

    props_tab: PropsTab,
    launch_input: String,

    minimize_to_tray: bool,
    start_with_windows: bool,

    developer_mode: bool,
    advanced_settings: bool,

    read_only: bool,

    cm_proxy: String,

    cm_direct_cidrs: String,

    cm_error: Option<String>,

    store_country: String,
    store_country_open: bool,

    art_requested: HashSet<AppId>,

    my_avatar_url: String,
    avatar_paths: HashMap<String, PathBuf>,
    avatars_requested: HashSet<String>,
    avatars_failed: HashSet<String>,

    connection_error: Option<String>,

    tray_installed: bool,
    hidden_to_tray: bool,
    auto_hidden_game: Option<AppId>,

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

    details_for: Option<AppId>,

    pending_achievement: Option<(AppId, String, String, bool)>,

    update: update::State,

    update_manual: bool,

    big_picture: big_picture::State,

    big_picture_restore_maximized: bool,

    window_size: iced::Size,

    gamepad: Option<gilrs::Gilrs>,
    gamepad_nav: gamepad::NavRepeat,
}

#[derive(Debug, Clone)]
pub enum Message {
    WindowOpened(iced::window::Id),

    WindowResized(iced::Size),
    Frame,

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

    NotificationsToggle,
    NotificationsClear(Option<u64>),

    NotificationsNoop,

    ProfileNoop,

    SpeedLimitSettled(SpeedLimit),

    CapturePoll,
    Downloads(downloads::Message),
    Settings(settings::Message),

    CloseRequested(iced::window::Id),

    TrayPoll,

    PropsTabSelected(PropsTab),
    LaunchOptionsChanged(String),
    LaunchOptionsSave,

    OpenFolder(String),

    VerifyRequested(AppId),

    VerifyCancel(AppId),

    DialogClose,
    DialogScrim,
    DialogNoop,
    InstallConfirm(AppId),
    CancelConfirm(AppId),
    SignOutConfirm,
    DirInputChanged(String),
    DirSave,

    DevConfirmAccept,
    UninstallAsk(AppId),
    UninstallConfirm(AppId),

    AchievementToggleConfirm,

    UpdateChecked(Result<Option<update::UpdateInfo>, String>),

    ProfileToggle,
    SetPresence(Presence),
    ProfileSettings,

    SnackAction,

    BigPictureEnter,
    BigPicture(big_picture::Message),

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
            advanced_settings: false,
            read_only: saved.read_only,
            cm_proxy: saved.cm_proxy,
            cm_direct_cidrs: saved.cm_direct_cidrs,
            cm_error: None,
            store_country: steam_backend::normalize_store_country(&saved.store_country)
                .unwrap_or(steam_backend::default_store_country())
                .to_string(),
            store_country_open: false,
            art_requested: HashSet::new(),
            my_avatar_url: String::new(),
            avatar_paths: HashMap::new(),
            avatars_requested: HashSet::new(),
            avatars_failed: HashSet::new(),
            connection_error: None,
            tray_installed: false,
            hidden_to_tray: false,
            auto_hidden_game: None,
            quitting: false,
            account: None,
            remember_me: false,
            accent: Accent::from_key(&saved.accent),
            speed_limit: saved.speed_limit,
            install_dir: steam_backend::settings::install_dir_or_default(&saved.install_dir),
            dir_input: String::new(),
            nav: NavDestination::Library,
            view_transition: None,
            presence: presence_from_model(saved.presence),
            profile: None,
            dialog: None,
            snack: None,
            details_for: None,
            pending_achievement: None,
            update: update::State::Checking,
            update_manual: false,
            big_picture: big_picture::State::new(),
            big_picture_restore_maximized: false,
            window_size: iced::Size::new(1320.0, 800.0),

            gamepad: gilrs::Gilrs::new().ok(),
            gamepad_nav: gamepad::NavRepeat::default(),
        };

        let capture_window_id = iced::window::oldest().then(|id| match id {
            Some(id) => Task::done(Message::WindowOpened(id)),
            None => Task::none(),
        });

        let update_check = Task::perform(update::check(), Message::UpdateChecked);

        (app, Task::batch([capture_window_id, run_backend.discard(), update_check]))
    }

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

        let frames = if self.hidden_to_tray {
            Subscription::none()
        } else if self.is_animating() || self.friends.any_typing() {
            iced::window::frames().map(|_| Message::Frame)
        } else if self.snack.is_some() {

            iced::time::every(Duration::from_millis(250)).map(|_| Message::Frame)
        } else {
            Subscription::none()
        };
        let close_requests = iced::window::close_requests().map(Message::CloseRequested);
        let window_resizes = iced::window::resize_events().map(|(_id, size)| Message::WindowResized(size));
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

        let big_picture_keys = if !self.hidden_to_tray && self.screen == ScreenKind::BigPicture {
            iced::keyboard::listen().filter_map(|event| match event {
                iced::keyboard::Event::KeyPressed { key, .. } => {
                    big_picture_key_action(&key).map(|action| Message::BigPicture(big_picture::Message::Action(action)))
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        let gamepad_poll = if !self.hidden_to_tray && self.screen == ScreenKind::BigPicture && self.gamepad.is_some() {
            iced::time::every(Duration::from_millis(33)).map(|_| Message::GamepadPoll)
        } else {
            Subscription::none()
        };

        let big_picture_clock = if !self.hidden_to_tray && self.screen == ScreenKind::BigPicture {
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Frame)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            self.backend.subscription().map(|event| Message::Backend(Box::new(event))),
            frames,
            close_requests,
            window_resizes,
            tray_poll,
            capture_poll,
            big_picture_keys,
            gamepad_poll,
            big_picture_clock,
        ])
    }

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
            || (self.screen == ScreenKind::BigPicture && (self.library.is_animating(now) || self.workshop.is_animating()))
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

                iced::window::size(id).map(Message::WindowResized)
            }
            Message::WindowResized(size) => {
                self.window_size = size;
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
            Message::Backend(event) => self.handle_backend(*event),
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
                self.request_art_visible();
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
                self.request_art_visible();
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
            Message::NotificationsNoop | Message::ProfileNoop => Task::none(),
            Message::SpeedLimitSettled(limit) => {
                if self.speed_limit == limit {
                    self.backend.send(Command::SetSpeedLimit(limit));
                }
                Task::none()
            }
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
                match msg {
                    settings::Message::CheckUpdateRequested => return self.start_update_check(true),
                    settings::Message::SpeedLimitChanged(limit) => {
                        self.speed_limit = limit;
                        return Task::perform(
                            async move {
                                tokio::time::sleep(Duration::from_millis(450)).await;
                                limit
                            },
                            Message::SpeedLimitSettled,
                        );
                    }
                    other => self.handle_settings(other),
                }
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
            Message::DevConfirmAccept => {
                self.confirm_developer_mode();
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
                if self.read_only {
                    self.show_snack("Read-only mode is on. Turn it off in Settings to change achievements.", None);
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
                self.backend.send(Command::SetPresence(presence_to_model(presence)));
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
                big_picture::Message::Action(action) => self.bp_action(action),
                big_picture::Message::Press(row, col) => {
                    let action = {
                        let ctx = big_picture::Ctx {
                            library: &self.library,
                            workshop: &self.workshop,
                            friends: &self.friends.snapshot.friends,
                            account: self.account.as_ref(),
                        };
                        self.big_picture.press(row, col, &ctx)
                    };
                    let task = self.apply_bp_action(action);
                    self.request_art_visible();
                    task
                }
            },
            Message::GamepadPoll => {
                let (direction, button_actions) = match self.gamepad.as_mut() {
                    Some(gilrs) => {
                        let mut actions = Vec::new();
                        while let Some(ev) = gilrs.next_event() {
                            if let gilrs::EventType::ButtonPressed(button, _) = ev.event {
                                if let Some(action) = gamepad::button_action(button) {
                                    actions.push(action);
                                }
                            }
                        }
                        (gamepad::direction(gilrs), actions)
                    }
                    None => (None, Vec::new()),
                };
                let mut actions = Vec::new();
                if let Some(action) = self.gamepad_nav.step(direction, Instant::now()) {
                    actions.push(action);
                }
                actions.extend(button_actions);
                Task::batch(actions.into_iter().map(|action| self.bp_action(action)))
            }
        }
    }
}
