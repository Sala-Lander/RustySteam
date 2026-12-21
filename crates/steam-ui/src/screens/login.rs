//! Login flow with M3 motion:
//!
//! * **Saved session** – one tap to continue with the stored account.
//! * **Credentials** – account name + password with inline field errors.
//! * **Steam Guard** – 5-character code.
//! * **Connecting** – big arc spinner, an indeterminate wavy progress bar
//!   and a three-step checklist whose items move from pending → spinner →
//!   pop-in check (420 ms per step).
//!
//! Every stage slides/scales in gently, the background is a collage of game
//! covers in slanted parallelograms (no technical session details in the
//! copy - just clear, friendly Dutch).

use std::time::Instant;

use iced::widget::{column, container, image, row, stack, text, text_input};
use iced::{Alignment, Color, ContentFit, Element, Length, Theme};

use crate::data::art;
use crate::data::mock;
use crate::data::model::Account;
use crate::icons::{self, icon};
use crate::motion::{self, Curve, STAGE};
use crate::theme::{self, Tokens};
use crate::token_store::CachedSession;
use crate::widgets::avatar::{self, Presence};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::{Pop, Zoom};
use crate::widgets::spinner::Spinner;
use crate::widgets::switch::Switch;
use crate::widgets::wave_progress::WaveProgress;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Saved,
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
pub const SAVED_STEPS: [&str; 3] = ["Sessie openen", "Verbinden met Steam", "Bibliotheek laden"];
pub const LOGIN_STEPS: [&str; 3] = ["Account controleren", "Beveiligingscode controleren", "Bibliotheek laden"];

const STEP_MS: u64 = 420;
const STEP_LEAD_MS: u64 = 50;
const DONE_TAIL_MS: u64 = 380;

struct ConnectState {
    steps: Vec<&'static str>,
    persona: String,
    started: Instant,
    finished: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    AccountChanged(String),
    PasswordChanged(String),
    RememberToggled(bool),
    GuardCodeChanged(String),
    Submit,
    SubmitGuard,
    ContinueSaved,
    UseDifferentAccount,
    BackToSaved,
    GuardBack,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    None,
    LoggedIn { account: Account, remember: bool },
}

pub struct State {
    stage: Stage,
    stage_started: Instant,
    /// Kept after "ander account gebruiken" so the user can go back.
    saved: Option<CachedSession>,
    has_saved: bool,
    user: String,
    password: String,
    code: String,
    remember: bool,
    error: Option<String>,
    error_field: Option<Field>,
    connect: Option<ConnectState>,
}

impl State {
    pub fn new(saved: Option<CachedSession>) -> Self {
        let has_saved = saved.is_some();
        Self {
            stage: if has_saved { Stage::Saved } else { Stage::Creds },
            stage_started: Instant::now(),
            saved,
            has_saved,
            user: String::new(),
            password: String::new(),
            code: String::new(),
            remember: has_saved,
            error: None,
            error_field: None,
            connect: None,
        }
    }

    /// State after signing out: straight to the credentials form, with the
    /// previous account name filled in and no saved session.
    pub fn for_sign_out(persona: String) -> Self {
        Self {
            stage: Stage::Creds,
            stage_started: Instant::now(),
            saved: None,
            has_saved: false,
            user: persona,
            password: String::new(),
            code: String::new(),
            remember: false,
            error: None,
            error_field: None,
            connect: None,
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
        self.stage_started = Instant::now();
        self.error = None;
        self.error_field = None;
    }

    fn begin_connect(&mut self, steps: &[&'static str], persona: String) {
        self.stage = Stage::Connecting;
        self.stage_started = Instant::now();
        self.error = None;
        self.error_field = None;
        self.connect = Some(ConnectState { steps: steps.to_vec(), persona, started: Instant::now(), finished: false });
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
                    self.error = Some("Vul je accountnaam in.".into());
                    self.error_field = Some(Field::User);
                } else if self.password.is_empty() {
                    self.error = Some("Vul je wachtwoord in.".into());
                    self.error_field = Some(Field::Pass);
                } else {
                    self.user = user;
                    self.set_stage(Stage::Guard);
                }
            }
            Message::SubmitGuard => {
                let code: String = self.code.trim().to_ascii_uppercase();
                self.error = None;
                self.error_field = None;
                if code.chars().count() < 5 {
                    self.error = Some("Vul de 5 tekens van je Steam Guard-code in.".into());
                    self.error_field = Some(Field::Code);
                } else {
                    self.code = code;
                    let persona = if self.user.trim().is_empty() {
                        mock::default_persona().to_string()
                    } else {
                        self.user.trim().to_string()
                    };
                    self.begin_connect(&LOGIN_STEPS, persona);
                }
            }
            Message::ContinueSaved => {
                if let Some(saved) = &self.saved {
                    let persona = saved.persona_name.clone();
                    self.user = persona.clone();
                    self.begin_connect(&SAVED_STEPS, persona);
                }
            }
            Message::UseDifferentAccount => {
                self.password.clear();
                self.set_stage(Stage::Creds);
            }
            Message::BackToSaved => {
                if self.has_saved {
                    self.set_stage(Stage::Saved);
                }
            }
            Message::GuardBack => self.set_stage(Stage::Creds),
        }
        Outcome::None
    }

    /// Advances the connecting animation; returns `LoggedIn` once all steps
    /// finished. Called from the app's frame message.
    pub fn advance(&mut self, now: Instant) -> Outcome {
        if self.stage != Stage::Connecting {
            return Outcome::None;
        }
        let Some(connect) = &mut self.connect else {
            return Outcome::None;
        };
        let total_ms = connect.steps.len() as u64 * STEP_MS + DONE_TAIL_MS;
        let elapsed_ms = now.saturating_duration_since(connect.started).as_millis() as u64;
        if elapsed_ms >= total_ms && !connect.finished {
            connect.finished = true;
            let persona = connect.persona.clone();
            return Outcome::LoggedIn { account: mock::account_for(persona), remember: self.remember };
        }
        Outcome::None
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
            Stage::Saved => self.saved_view(tokens),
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

    fn saved_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let persona = self
            .saved
            .as_ref()
            .map(|s| s.persona_name.clone())
            .unwrap_or_else(|| mock::default_persona().to_string());
        let initial = persona.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());

        let avatar_el = container(avatar::avatar::<Message>(&initial, 72.0, Presence::Online, tokens))
            .width(Length::Fill)
            .align_x(Alignment::Center);

        let reassurance = container(
            row![
                icon(icons::SHIELD, 16.0, move |_t| tokens.primary()),
                text("Snel verdergaan zonder opnieuw in te loggen").size(12),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .style(|_t: &Theme| container::Style {
            background: Some(iced::Background::Color(theme::SURFACE_LOW)),
            border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
            ..container::Style::default()
        });

        let continue_btn = AnimatedButton::new(
            row![
                icon(icons::ARROW_RIGHT, 18.0, move |_t| tokens.on_primary()),
                text(format!("Doorgaan als {persona}")).size(15),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(theme::padding4(14.0, 24.0, 14.0, 24.0))
        .clip_radius(theme::PILL)
        .on_press(Message::ContinueSaved)
        .style(theme::button_style::filled(tokens));

        let other_btn = AnimatedButton::new(text("Ander account gebruiken").size(14).width(Length::Fill).align_x(Alignment::Center))
            .width(Length::Fill)
            .padding(theme::padding4(9.0, 12.0, 9.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::UseDifferentAccount)
            .style(theme::button_style::text_muted);

        column![
            avatar_el,
            text("Welkom terug")
                .size(26)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill)
                .align_x(Alignment::Center),
            text(format!("Opgeslagen sessie gevonden voor {persona}"))
                .size(14)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center),
            container(reassurance).width(Length::Fill).align_x(Alignment::Center),
            column![continue_btn, other_btn].spacing(6).width(Length::Fill),
        ]
        .spacing(12)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .into()
    }

    fn creds_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.push(
            text("Inloggen")
                .size(26)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .into(),
        );
        items.push(
            text("Meld je aan met je Steam-account.")
                .size(14)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
        if let Some(err) = &self.error {
            items.push(error_banner(err, tokens));
        }
        items.push(field(
            "Accountnaam",
            "Bijvoorbeeld lander_calcoen",
            &self.user,
            Message::AccountChanged,
            false,
            self.error_field == Some(Field::User),
            tokens,
            None,
        ));
        items.push(field(
            "Wachtwoord",
            "Je wachtwoord",
            &self.password,
            Message::PasswordChanged,
            true,
            self.error_field == Some(Field::Pass),
            tokens,
            Some(Message::Submit),
        ));

        let remember_row: Element<'_, Message> = row![
            column![
                text("Sessie onthouden")
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Snel opnieuw inloggen op dit apparaat")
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
            text("Inloggen")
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

        if self.has_saved {
            let back = AnimatedButton::new(
                text("Terug naar opgeslagen sessie")
                    .size(14)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(theme::padding4(9.0, 12.0, 9.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::BackToSaved)
            .style(theme::button_style::text(tokens));
            items.push(back.into());
        }

        column(items).spacing(14).width(Length::Fill).into()
    }

    fn guard_view(&self, tokens: Tokens) -> Element<'_, Message> {
        let persona = if self.user.trim().is_empty() { mock::default_persona() } else { self.user.trim() };

        let back = AnimatedButton::new(
            row![
                icon(icons::BACK, 17.0, move |_t| tokens.primary()),
                text("Terug").size(13),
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
        items.push(
            text(format!("Voer de 5 tekens in uit je Steam-app of e-mail voor {persona}."))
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
        items.push(
            text("Demo: elke code van 5 tekens werkt.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
        );
        let verify = AnimatedButton::new(
            text("Verifiëren")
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
        let now = Instant::now();
        let connect = self.connect.as_ref();
        let steps: &[&'static str] = connect.map(|c| c.steps.as_slice()).unwrap_or(&[]);
        let elapsed_ms = connect.map(|c| now.saturating_duration_since(c.started).as_millis() as u64).unwrap_or(0);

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
            let active_at = i as u64 * STEP_MS + STEP_LEAD_MS;
            let done_at = (i as u64 + 1) * STEP_MS;
            let status = if elapsed_ms >= done_at {
                StepStatus::Done
            } else if elapsed_ms >= active_at {
                StepStatus::Active
            } else {
                StepStatus::Pending
            };
            rows.push(step_row(label, status, tokens));
        }

        column![
            spinner,
            text("Verbinden met Steam…")
                .size(20)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill)
                .align_x(Alignment::Center),
            text("Even geduld.")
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
    let icon_el: Element<'a, Message> = match status {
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
        StepStatus::Done => {
            let check: Element<'a, Message> = icon(icons::CHECK, 17.0, move |_t| tokens.primary()).into();
            Pop::new(check, true).into()
        }
    };
    let icon_slot = container(icon_el)
        .width(Length::Fixed(22.0))
        .height(Length::Fixed(22.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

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
