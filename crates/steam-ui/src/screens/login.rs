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
use crate::widgets::qr::QrCodeView;
use crate::widgets::spinner::Spinner;
use crate::widgets::switch::Switch;
use crate::widgets::wave_progress::WaveProgress;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Creds,
    Guard,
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

/// Width of the QR panel beside the password form.
const QR_PANEL_WIDTH: f32 = 232.0;
/// Gap between the password form and the QR panel.
const QR_GAP: f32 = 48.0;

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
    /// Ask the backend for a new QR code (the old one expired).
    QrRefresh,
    SubmitGuard,
    GuardBack,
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
    /// The `s.team` link to draw as a QR code, once the backend sent it.
    qr_url: Option<String>,
    /// Why the QR code is gone (expired, or Steam did not answer).
    qr_failed: Option<String>,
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
            qr_failed: None,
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
            qr_failed: None,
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
            Message::RememberToggled(value) => {
                self.remember = value;
                if self.stage == Stage::Creds {
                    return Outcome::Command(Command::QrRemember(value));
                }
            }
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
                    // A password sign-in replaces the QR sign-in.
                    self.qr_url = None;
                    self.qr_failed = None;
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
            Message::QrRefresh => {
                self.qr_url = None;
                self.qr_failed = None;
                return Outcome::Command(Command::LoginQr { remember: self.remember });
            }
            Message::GuardBack => {
                self.qr_url = None;
                self.qr_failed = None;
                self.set_stage(Stage::Creds);
                // Show a fresh QR code beside the form again.
                return Outcome::Command(Command::LoginQr { remember: self.remember });
            }
        }
        Outcome::None
    }

    // -- backend events ---------------------------------------------------

    /// A sign-in step from the backend. Only the connecting checklist is
    /// driven by it; steps that arrive while the form is still visible are
    /// the real work happening before the next prompt.
    pub fn on_step(&mut self, step: LoginStep) {
        if self.stage == Stage::Creds && self.qr_url.is_some() && step == LoginStep::LoadingLibrary {
            // The phone approved the sign-in: swap the form and the QR code
            // for the same connecting checklist that the password flow ends on.
            self.qr_url = None;
            self.qr_failed = None;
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

    /// The backend started a QR sign-in and sent the link for the code.
    pub fn on_qr(&mut self, url: String) {
        if self.stage == Stage::Creds {
            self.qr_url = Some(url);
            self.qr_failed = None;
        }
    }

    /// The QR sign-in stopped: the code expired or Steam did not answer.
    /// The form stays usable; the QR panel shows the message and a refresh.
    pub fn on_qr_failed(&mut self, message: String) {
        if self.stage == Stage::Creds {
            self.qr_url = None;
            self.qr_failed = Some(message);
        }
    }

    /// Signing in finished. Clears the secrets and leaves the checklist on
    /// "all done", so it stays visible while the screen fades out.
    pub fn on_logged_in(&mut self) -> Outcome {
        self.password.clear();
        self.code.clear();
        self.qr_url = None;
        self.qr_failed = None;
        if let Some(connect) = &mut self.connect {
            connect.active = connect.steps.len();
        }
        Outcome::LoggedIn
    }

    /// Signing in failed; `message` is already a friendly text from the
    /// backend. Wrong credentials go back to the form, a wrong Guard code
    /// back to the code form; other kinds leave the form visible too. When
    /// the form comes back, the QR code beside it is made again.
    pub fn on_failed(&mut self, kind: LoginErrorKind, message: String) -> Outcome {
        self.connect = None;
        self.qr_url = None;
        self.qr_failed = None;
        let was_showing = self.stage != Stage::Creds;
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
        if was_showing && self.stage == Stage::Creds {
            Outcome::Command(Command::LoginQr { remember: self.remember })
        } else {
            Outcome::None
        }
    }

    /// True while the connecting flow runs or a stage is still sliding in.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.stage == Stage::Connecting
            || (self.stage == Stage::Creds && self.qr_url.is_none() && self.qr_failed.is_none())
            || now.saturating_duration_since(self.stage_started) < STAGE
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
            .width(Length::Fixed(800.0))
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

        let form = column(items).spacing(14).width(Length::Fill);

        let body_row = row![form, self.qr_panel(tokens)]
            .spacing(QR_GAP)
            .width(Length::Fill);

        // Thin rule between the form and the QR code, like the real Steam
        // sign-in window: one screen, both ways to sign in. It sits on top of
        // the row in a stack, so it takes the height of the row content and
        // does not stretch the card to the full window height.
        let divider = container(
            container(theme::space(Length::Fixed(1.0), Length::Fill))
                .height(Length::Fill)
                .style(|_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(theme::OUTLINE_VARIANT)),
                    ..container::Style::default()
                }),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, QR_PANEL_WIDTH + QR_GAP / 2.0, 0.0, 0.0))
        .align_x(Alignment::End);

        stack![body_row, divider].width(Length::Fill).into()
    }

    /// The QR sign-in beside the password form, like the real Steam app:
    /// scan the code with the phone, or type the account name and password.
    /// When the code expires the panel shows a small Refresh button.
    fn qr_panel(&self, tokens: Tokens) -> Element<'_, Message> {
        let heading = container(
            row![
                icon(icons::QR, 16.0, move |_t| tokens.primary()),
                text("Or sign in with QR code")
                    .size(14)
                    .font(iced::Font {
                        weight: iced::font::Weight::Medium,
                        ..iced::Font::DEFAULT
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center);

        let hint = text("Open the Steam mobile app on your phone and scan the code.")
            .size(12)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) });

        let code_size = 190.0;
        let body: Element<'_, Message> = if let Some(message) = &self.qr_failed {
            Self::qr_retry_box(message, tokens)
        } else if let Some(url) = &self.qr_url {
            match QrCodeView::new(url, code_size) {
                Some(code) => container(
                    container(code.view::<Message>(code_size))
                        .padding(10)
                        .style(|_t: &Theme| container::Style {
                            background: Some(iced::Background::Color(Color::WHITE)),
                            border: iced::Border {
                                radius: 20.0.into(),
                                ..iced::Border::default()
                            },
                            ..container::Style::default()
                        }),
                )
                .width(Length::Fixed(210.0))
                .height(Length::Fixed(210.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
                None => Self::qr_retry_box("Could not draw the QR code. Press Refresh to try again.", tokens),
            }
        } else {
            container(
                Spinner::new(32.0, tokens.primary())
                    .track_visible(false)
                    .thickness(3.2)
                    .view(),
            )
            .width(Length::Fixed(210.0))
            .height(Length::Fixed(210.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(qr_box_style)
            .into()
        };

        let mut items: Vec<Element<'_, Message>> = vec![heading.into(), hint.into(), body];
        if self.qr_url.is_some() {
            items.push(
                container(
                    row![
                        Spinner::new(14.0, tokens.primary())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Waiting until you approve the sign-in in the Steam app…")
                            .size(11)
                            .width(Length::Fill)
                            .style(|t: &Theme| iced::widget::text::Style {
                                color: Some(theme::color::muted(t))
                            }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
            );
            // Small Refresh button under the code, so a new code can be asked
            // at any time, not only after the code expired.
            items.push(
                container(Self::qr_refresh_button(tokens))
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .into(),
            );
        }

        container(column(items).spacing(12).width(Length::Fill))
            .width(Length::Fixed(QR_PANEL_WIDTH))
            .into()
    }

    /// The QR panel box shown when there is no code to scan: the message and
    /// a small Refresh button that asks the backend for a new code.
    fn qr_retry_box<'a>(message: &str, tokens: Tokens) -> Element<'a, Message> {
        let refresh = Self::qr_refresh_button(tokens);

        container(
            column![
                icon(icons::QR, 34.0, |_t| theme::OUTLINE),
                text(message.to_string())
                    .size(12)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                refresh,
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(210.0))
        .height(Length::Fixed(210.0))
        .padding(14)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(qr_box_style)
        .into()
    }

    /// Small Refresh button for the QR panel: asks the backend for a new code.
    fn qr_refresh_button<'a>(tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(
        row![
            icon(icons::SYNC, 15.0, move |_t| tokens.on_secondary_container()),
            text("Refresh")
                .size(13)
                .font(iced::Font {
                    weight: iced::font::Weight::Medium,
                    ..iced::Font::DEFAULT
                }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(Message::QrRefresh)
    .style(theme::button_style::tonal(tokens))
    .into()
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

/// Soft background of the QR panel box (loading and expired states).
fn qr_box_style(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(theme::SURFACE_LOW)),
        border: iced::Border { radius: 20.0.into(), ..iced::Border::default() },
        ..container::Style::default()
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
