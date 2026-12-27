//! Login flow with M3 motion:
//!
//! * **Credentials** – account name + password with inline field errors.
//! * **Steam Guard** – 5-character code.
//! * **Connecting** – big arc spinner, an indeterminate wavy progress bar
//!   and a checklist whose items move from pending → spinner → pop-in
//!   check. The backend (`steam-backend`) sends the steps, the Steam Guard
//!   prompt and the final account; this screen only shows them.
//!
//! Every stage slides/scales in gently, the background is a collage of game
//! covers in slanted parallelograms (no technical session details in the
//! copy - just clear, friendly English).

use std::time::Instant;

use iced::widget::{column, container, image, row, stack, text, text_input};
use iced::{Alignment, Color, ContentFit, Element, Length, Theme};
use steam_backend::{Command, GuardPrompt, LoginErrorKind, LoginStep};

use crate::data::art;
use crate::icons::{self, icon};
use crate::motion::{self, Curve, STAGE};
use crate::theme::{self, Tokens};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::{Pop, Zoom};
use crate::widgets::spinner::Spinner;
use crate::widgets::switch::Switch;
use crate::widgets::wave_progress::WaveProgress;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Creds,
    Guard,
    /// Showing a QR code to scan with the Steam mobile app, waiting for it
    /// to be approved.
    Qr,
    Connecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    User,
    Pass,
    Code,
}

/// Short, non-technical step labels shown while connecting.
pub const LOGIN_STEPS: [&str; 3] = ["Checking account", "Checking Steam Guard", "Loading library"];

/// The connecting checklist; every item before `active` is done.
struct ConnectState {
    steps: Vec<&'static str>,
    active: usize,
}

#[derive(Debug, Clone)]
pub enum Message {
    AccountChanged(String),
    PasswordChanged(String),
    RememberToggled(bool),
    GuardCodeChanged(String),
    Submit,
    SubmitGuard,
    GuardBack,
    /// "Sign in with QR code" on the credentials form.
    SwitchToQr,
    /// Back to the credentials form from the QR stage.
    QrBack,
}

/// What the login screen asks the app to do after a message or an event.
#[derive(Debug, Clone)]
pub enum Outcome {
    None,
    /// Send this command over the backend bridge.
    Command(Command),
    LoggedIn,
}

pub struct State {
    stage: Stage,
    stage_started: Instant,
    user: String,
    password: String,
    code: String,
    remember: bool,
    error: Option<String>,
    error_field: Option<Field>,
    connect: Option<ConnectState>,
    /// The QR URL the backend last sent, and its rendered image. Replaced
    /// together whenever `Event::LoginQrCode` arrives with a new URL.
    qr_url: Option<String>,
    qr_image: Option<image::Handle>,
}

impl State {
    pub fn new() -> Self {
        Self {
            stage: Stage::Creds,
            stage_started: Instant::now(),
            user: String::new(),
            password: String::new(),
            code: String::new(),
            remember: false,
            error: None,
            error_field: None,
            connect: None,
            qr_url: None,
            qr_image: None,
        }
    }

    /// State after signing out: straight to the credentials form, with the
    /// previous account name filled in.
    pub fn for_sign_out(persona: String) -> Self {
        Self {
            stage: Stage::Creds,
            stage_started: Instant::now(),
            user: persona,
            password: String::new(),
            code: String::new(),
            remember: false,
            error: None,
            error_field: None,
            connect: None,
            qr_url: None,
            qr_image: None,
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
        self.stage_started = Instant::now();
        self.error = None;
        self.error_field = None;
    }

    fn begin_connect(&mut self, active: usize) {
        self.stage = Stage::Connecting;
        self.stage_started = Instant::now();
        self.error = None;
        self.error_field = None;
        self.connect = Some(ConnectState { steps: LOGIN_STEPS.to_vec(), active });
    }

    pub fn update(&mut self, message: Message) -> Outcome {
        match message {
            Message::AccountChanged(value) => {
                self.user = value;
                if self.error_field == Some(Field::User) {
                    self.error = None;
                    self.error_field = None;
                }
            }
            Message::PasswordChanged(value) => {
                self.password = value;
                if self.error_field == Some(Field::Pass) {
                    self.error = None;
                    self.error_field = None;
                }
            }
            Message::RememberToggled(value) => self.remember = value,
            Message::GuardCodeChanged(value) => {
                self.code = value
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(5)
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                if self.error_field == Some(Field::Code) {
                    self.error = None;
                    self.error_field = None;
                }
            }
            Message::Submit => {
                let user = self.user.trim().to_string();
                self.error = None;
                self.error_field = None;
                if user.is_empty() {
                    self.error = Some("Enter your account name.".into());
                    self.error_field = Some(Field::User);
                } else if self.password.is_empty() {
                    self.error = Some("Enter your password.".into());
                    self.error_field = Some(Field::Pass);
                } else {
                    self.user = user;
                    // Show the connecting checklist while the backend checks
                    // the account with Steam; the backend answers with the
                    // Steam Guard prompt, a failure or the signed-in account.
                    self.begin_connect(0);
                    return Outcome::Command(Command::Login {
                        account: self.user.clone(),
                        password: self.password.clone(),
                        remember: self.remember,
                    });
                }
            }
            Message::SubmitGuard => {
                let code: String = self.code.trim().to_ascii_uppercase();
                self.error = None;
                self.error_field = None;
                if code.chars().count() < 5 {
                    self.error = Some("Enter the 5 characters of your Steam Guard code.".into());
                    self.error_field = Some(Field::Code);
                } else {
                    self.code = code;
                    // "Account controleren" is already done; the code is
                    // being checked next. The backend confirms with events.
                    self.begin_connect(1);
                    return Outcome::Command(Command::SubmitGuard { code: self.code.clone() });
                }
            }
            Message::GuardBack => {
                self.set_stage(Stage::Creds);
                return Outcome::Command(Command::CancelLogin);
            }
            Message::SwitchToQr => {
                self.qr_url = None;
                self.qr_image = None;
                self.set_stage(Stage::Qr);
                return Outcome::Command(Command::LoginWithQr);
            }
            Message::QrBack => {
                self.set_stage(Stage::Creds);
                return Outcome::Command(Command::CancelLogin);
            }
        }
        Outcome::None
    }

    // -- backend events ---------------------------------------------------

    /// A sign-in step from the backend. Only the connecting checklist is
    /// driven by it; steps that arrive while the form is still visible are
    /// the real work happening before the next prompt.
    pub fn on_step(&mut self, step: LoginStep) {
        if self.stage == Stage::Qr && step == LoginStep::LoadingLibrary {
            // The phone approved the sign-in: swap the QR code for the same
            // connecting checklist the credentials flow ends on.
            self.begin_connect(2);
            return;
        }
        if self.stage != Stage::Connecting {
            return;
        }
        let Some(connect) = &mut self.connect else {
            return;
        };
        let index = match step {
            LoginStep::CheckingAccount => 0,
            LoginStep::CheckingGuard => 1,
            LoginStep::LoadingLibrary => 2,
        };
        if index >= connect.active {
            connect.active = index;
        }
    }

    /// A QR code (or a replacement for one Steam rotated before it was
    /// scanned) to show on the QR stage.
    pub fn on_qr_code(&mut self, url: String) {
        if self.stage != Stage::Qr {
            // Stale event from an attempt the user has since left or
            // cancelled.
            return;
        }
        if self.qr_url.as_deref() != Some(url.as_str()) {
            self.qr_image = crate::qr::render(&url);
            self.qr_url = Some(url);
        }
    }

    /// The backend found a saved session and signs in with its token:
    /// show the connecting checklist straight away.
    pub fn on_resuming(&mut self) {
        self.remember = true;
        self.begin_connect(0);
    }

    /// Steam wants a Steam Guard code: show the code form.
    pub fn on_guard(&mut self, _prompt: GuardPrompt) {
        self.connect = None;
        self.set_stage(Stage::Guard);
    }

    /// Signing in finished. Clears the secrets and leaves the checklist on
    /// "all done", so it stays visible while the screen fades out.
    pub fn on_logged_in(&mut self) -> Outcome {
        self.password.clear();
        self.code.clear();
        if let Some(connect) = &mut self.connect {
            connect.active = connect.steps.len();
        }
        Outcome::LoggedIn
    }

    /// Signing in failed; `message` is already a friendly text from the
    /// backend. Wrong credentials go back to the form, a wrong Guard code
    /// back to the code form; other kinds leave the form visible too.
    pub fn on_failed(&mut self, kind: LoginErrorKind, message: String) {
        self.connect = None;
        match kind {
            LoginErrorKind::GuardCode => {
                if self.stage != Stage::Guard {
                    self.stage = Stage::Guard;
                    self.stage_started = Instant::now();
                }
                self.error = Some(message);
                self.error_field = Some(Field::Code);
            }
            _ => {
                if self.stage != Stage::Creds {
                    self.stage = Stage::Creds;
                    self.stage_started = Instant::now();
                }
                self.error = Some(message);
                self.error_field = match kind {
                    LoginErrorKind::Credentials => Some(if self.user.contains('@') { Field::User } else { Field::Pass }),
                    _ => None,
                };
            }
        }
    }

    /// True while the connecting flow runs or a stage is still sliding in.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.stage == Stage::Connecting || now.saturating_duration_since(self.stage_started) < STAGE
    }

    pub fn view(&self, tokens: Tokens) -> Element<'_, Message> {
        let backdrop: Element<'_, Message> = image(art::login_collage())
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Cover)
            .into();

        let shade = container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_t: &Theme| container::Style {
                background: Some(iced::Background::Color(iced::Color { a: 0.12, ..theme::BACKDROP })),
                ..container::Style::default()
            });

        let body: Element<'_, Message> = match self.stage {
            Stage::Creds => self.creds_view(tokens),
            Stage::Guard => self.guard_view(tokens),
            Stage::Qr => self.qr_view(tokens),
            Stage::Connecting => self.connecting_view(tokens),
        };

        // Gentle enter motion for each stage: small rise + scale with the
        // emphasized decelerate curve (no bounce on text-heavy content).
        let t = motion::eased(self.stage_started, STAGE, Curve::EmphDecel, Instant::now());
        let body = Zoom::new(body)
            .scale(0.975 + 0.025 * t)
            .shift(0.0, 10.0 * (1.0 - t))
            .clip_pad(24.0);

        let brand = row![
            container(
                text("R")
                    .size(26)
                    .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
                    .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::hex(0x0b0b0e)) }),
            )
            .width(Length::Fixed(48.0))
            .height(Length::Fixed(48.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(background_gradient(tokens)),
                border: iced::Border { radius: 14.0.into(), ..iced::Border::default() },
                ..container::Style::default()
            }),
            text("RustySteam")
                .size(20)
                .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT }),
        ]
        .spacing(14)
        .align_y(Alignment::Center);

        let card = container(column![brand, body].spacing(22))
            .width(Length::Fixed(400.0))
            .padding(theme::padding4(30.0, 28.0, 26.0, 28.0))
            .style(theme::surface::login_card);

        let centered = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .padding(20);

        stack![backdrop, shade, centered].width(Length::Fill).height(Length::Fill).into()
    }

    // -- stages ----------------------------------------------------------

    fn creds_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.push(
            text("Sign in")
                .size(26)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .into(),
        );
        items.push(
            text("Sign in with your Steam account.")
                .size(14)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
        if let Some(err) = &self.error {
            items.push(error_banner(err, tokens));
        }
        items.push(field(
            "Account name",
            "For example steam_user",
            &self.user,
            Message::AccountChanged,
            false,
            self.error_field == Some(Field::User),
            tokens,
            None,
        ));
        items.push(field(
            "Password",
            "Your password",
            &self.password,
            Message::PasswordChanged,
            true,
            self.error_field == Some(Field::Pass),
            tokens,
            Some(Message::Submit),
        ));

        let remember_row: Element<'_, Message> = row![
            column![
                text("Remember session")
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Sign in again quickly on this device")
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(2)
            .width(Length::Fill),
            Switch::new(self.remember, tokens).on_toggle(Message::RememberToggled(!self.remember)),
        ]
        .align_y(Alignment::Center)
        .spacing(12)
        .into();
        items.push(remember_row);

        let submit = AnimatedButton::new(
            text("Sign in")
                .size(15)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(theme::padding4(14.0, 24.0, 14.0, 24.0))
        .clip_radius(theme::PILL)
        .on_press(Message::Submit)
        .style(theme::button_style::filled(tokens));
        items.push(submit.into());

        let qr_link = AnimatedButton::new(
            row![
                icon(icons::QR, 16.0, move |_t| tokens.primary()),
                text("Sign in with QR code").size(13),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
        .clip_radius(theme::PILL)
        .on_press(Message::SwitchToQr)
        .style(theme::button_style::text(tokens));
        items.push(container(qr_link).width(Length::Fill).align_x(Alignment::Center).into());

        column(items).spacing(14).width(Length::Fill).into()
    }

    fn qr_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let back = AnimatedButton::new(
            row![
                icon(icons::BACK, 17.0, move |_t| tokens.primary()),
                text("Back").size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
        .clip_radius(theme::PILL)
        .on_press(Message::QrBack)
        .style(theme::button_style::text(tokens));

        let code_box: Element<'_, Message> = if let Some(handle) = &self.qr_image {
            container(
                image(handle.clone())
                    .width(Length::Fixed(220.0))
                    .height(Length::Fixed(220.0))
                    .content_fit(ContentFit::Contain),
            )
            .padding(14)
            .style(|_t: &Theme| container::Style {
                background: Some(iced::Background::Color(iced::Color::WHITE)),
                border: iced::Border { radius: 16.0.into(), ..iced::Border::default() },
                ..container::Style::default()
            })
            .into()
        } else {
            container(
                Spinner::new(36.0, tokens.primary())
                    .track_visible(false)
                    .thickness(3.4)
                    .at(theme::now_secs())
                    .view(),
            )
            .width(Length::Fixed(248.0))
            .height(Length::Fixed(248.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_t: &Theme| container::Style {
                background: Some(iced::Background::Color(theme::SURFACE_HIGH)),
                border: iced::Border { color: theme::OUTLINE_VARIANT, width: 1.0, radius: 16.0.into() },
                ..container::Style::default()
            })
            .into()
        };

        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.push(container(back).width(Length::Fill).align_x(Alignment::Start).into());
        items.push(
            text("Scan with the Steam app")
                .size(24)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );
        items.push(
            text("Open Steam on your phone, tap the camera icon and scan this code to sign in.")
                .size(13)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );
        if let Some(err) = &self.error {
            items.push(error_banner(err, tokens));
        }
        items.push(container(code_box).width(Length::Fill).align_x(Alignment::Center).into());
        items.push(
            text("Waiting for approval…")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );

        column(items).spacing(14).width(Length::Fill).into()
    }

    fn guard_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let persona = self.user.trim();

        let back = AnimatedButton::new(
            row![
                icon(icons::BACK, 17.0, move |_t| tokens.primary()),
                text("Back").size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
        .clip_radius(theme::PILL)
        .on_press(Message::GuardBack)
        .style(theme::button_style::text(tokens));

        let shield = container(
            container(icon(icons::SHIELD, 32.0, move |_t| tokens.primary()))
                .width(Length::Fixed(72.0))
                .height(Length::Fixed(72.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(|_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(theme::SURFACE_HIGH)),
                    border: iced::Border { color: theme::OUTLINE_VARIANT, width: 1.0, radius: 36.0.into() },
                    ..container::Style::default()
                }),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center);

        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.push(container(back).width(Length::Fill).align_x(Alignment::Start).into());
        items.push(shield.into());
        items.push(
            text("Steam Guard")
                .size(26)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );
        let prompt = if persona.is_empty() {
            "Enter the 5 characters from your Steam app or e-mail.".to_string()
        } else {
            format!("Enter the 5 characters from your Steam app or e-mail for {persona}.")
        };
        items.push(
            text(prompt)
                .size(14)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );
        if let Some(err) = &self.error {
            items.push(error_banner(err, tokens));
        }
        let mut code_input = text_input("•••••", &self.code)
            .on_input(Message::GuardCodeChanged)
            .on_submit(Message::SubmitGuard)
            .padding(theme::padding4(15.0, 14.0, 15.0, 14.0))
            .size(18)
            .width(Length::Fill)
            .style(field_input_style(tokens, self.error_field == Some(Field::Code)));
        code_input = code_input.align_x(Alignment::Center);
        items.push(
            column![
                field_label("Code", self.error_field == Some(Field::Code)),
                code_input,
            ]
            .spacing(6)
            .into(),
        );
        let verify = AnimatedButton::new(
            text("Verify")
                .size(15)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(theme::padding4(14.0, 24.0, 14.0, 24.0))
        .clip_radius(theme::PILL)
        .on_press(Message::SubmitGuard)
        .style(theme::button_style::filled(tokens));
        items.push(verify.into());

        column(items).spacing(12).width(Length::Fill).into()
    }

    fn connecting_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let connect = self.connect.as_ref();
        let steps: &[&'static str] = connect.map(|c| c.steps.as_slice()).unwrap_or(&[]);
        let active = connect.map(|c| c.active).unwrap_or(0);

        let spinner = container(
            Spinner::new(42.0, tokens.primary())
                .track_visible(false)
                .thickness(3.8)
                .at(theme::now_secs())
                .view(),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center);

        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for (i, label) in steps.iter().enumerate() {
            let status = if i < active {
                StepStatus::Done
            } else if i == active {
                StepStatus::Active
            } else {
                StepStatus::Pending
            };
            rows.push(step_row(label, status, tokens));
        }

        column![
            spinner,
            text("Connecting to Steam…")
                .size(20)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill)
                .align_x(Alignment::Center),
            text("One moment.")
                .size(14)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center),
            WaveProgress::indeterminate()
                .primary(tokens.primary())
                .track(tokens.secondary_container())
                .view(Length::Fill, Some(16.0)),
            column(rows).spacing(6).width(Length::Fill),
        ]
        .spacing(10)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepStatus {
    Pending,
    Active,
    Done,
}

fn step_row<'a>(label: &'static str, status: StepStatus, tokens: Tokens) -> Element<'a, Message> {
    // The check stays in the tree for every state, so `Pop` really springs
    // it in when the step finishes; while the step is pending or busy the
    // ring/spinner sits on top of it in the same 22 x 22 slot.
    let done = status == StepStatus::Done;
    let check: Element<'a, Message> = Pop::new(icon(icons::CHECK, 17.0, move |_t| tokens.primary()), done).into();
    let indicator: Element<'a, Message> = match status {
        StepStatus::Pending => container(theme::space(Length::Fixed(16.0), Length::Fixed(16.0)))
            .style(|_t: &Theme| container::Style {
                border: iced::Border { color: theme::OUTLINE, width: 2.0, radius: 10.0.into() },
                ..container::Style::default()
            })
            .into(),
        StepStatus::Active => Spinner::new(18.0, tokens.primary())
            .track_visible(false)
            .thickness(2.2)
            .at(theme::now_secs())
            .view(),
        StepStatus::Done => theme::space(Length::Fixed(16.0), Length::Fixed(16.0)).into(),
    };
    let icon_slot: Element<'a, Message> = stack![
        container(check)
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
        container(indicator)
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    ]
    .width(Length::Fixed(22.0))
    .height(Length::Fixed(22.0))
    .into();

    let (fg, bg) = match status {
        StepStatus::Pending => (theme::ON_SURFACE_VARIANT, theme::SURFACE_LOW),
        StepStatus::Active => (theme::ON_SURFACE, theme::SURFACE_HIGH),
        StepStatus::Done => (theme::ON_SURFACE, Color { a: 0.0, ..theme::SURFACE_LOW }),
    };
    container(
        row![icon_slot, text(label).size(13).style(move |_t: &Theme| iced::widget::text::Style { color: Some(fg) })]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(iced::Background::Color(bg)),
        border: iced::Border { radius: 12.0.into(), ..iced::Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn error_banner<'a>(message: &str, _tokens: Tokens) -> Element<'a, Message> {
    container(
        row![
            icon(icons::INFO, 17.0, |_t| theme::ERROR),
            text(message.to_string()).size(13).style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ERROR) }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(theme::surface::error_banner)
    .into()
}

fn field_label<'a>(label: &'static str, error: bool) -> Element<'a, Message> {
    text(label)
        .size(12)
        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(if error { theme::ERROR } else { theme::ON_SURFACE_VARIANT }) })
        .into()
}

#[allow(clippy::too_many_arguments)]
fn field<'a>(
    label: &'static str,
    placeholder: &'static str,
    value: &str,
    on_input: fn(String) -> Message,
    secure: bool,
    error: bool,
    tokens: Tokens,
    on_submit: Option<Message>,
) -> Element<'a, Message> {
    let mut input = text_input(placeholder, value)
        .on_input(on_input)
        .padding(theme::padding4(15.0, 14.0, 15.0, 14.0))
        .size(15)
        .width(Length::Fill)
        .style(field_input_style(tokens, error));
    if secure {
        input = input.secure(true);
    }
    if let Some(msg) = on_submit {
        input = input.on_submit(msg);
    }
    column![field_label(label, error), input].spacing(6).into()
}

fn background_gradient(tokens: Tokens) -> iced::Background {
    use iced::gradient::Linear;
    use iced::Radians;
    iced::Background::Gradient(iced::Gradient::Linear(
        Linear::new(Radians(std::f32::consts::FRAC_PI_4))
            .add_stop(0.0, tokens.primary())
            .add_stop(1.0, tokens.tertiary()),
    ))
}

fn field_input_style(tokens: Tokens, error: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        if error {
            theme::input_style::invalid(tokens)(theme, status)
        } else {
            theme::input_style::normal(tokens)(theme, status)
        }
    }
}
