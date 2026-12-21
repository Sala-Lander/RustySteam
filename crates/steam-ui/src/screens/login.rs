//! The login screen: account name + password, an optional Steam Guard
//! step, and a "remember me" checkbox that - on success - saves the
//! session via [`crate::token_store`] so next launch can skip straight
//! past this screen.
//!
//! This phase has no real network: [`Step`] walks through the same shape
//! the live flow will have (`steam_cm::CmConnection::connect` ->
//! `steam_auth::begin_auth_session_via_credentials` -> optionally
//! `submit_steam_guard_code` -> `steam_auth::poll_until_tokens` ->
//! `steam_session::LoggedOnSession::log_on`, per `steam-cli`'s own
//! `main.rs`) with each step replaced by a short simulated delay, so the
//! loading/error states are real and wiring the real calls in later is a
//! matter of swapping what each `Task` does, not how this screen is built.

use iced::widget::{button, checkbox, column, container, row, text, text_input};
use iced::{Alignment, Element, Length, Task};

use crate::data::mock::{MOCK_PERSONA, MOCK_STEAM_ID, MOCK_STEP_DELAY};
use crate::data::model::Account;
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::token_store::CachedSession;
use crate::widgets::avatar::{self, Presence};
use crate::widgets::spinner::Spinner;

#[derive(Debug, Clone)]
pub enum Message {
    AccountNameChanged(String),
    PasswordChanged(String),
    RememberMeToggled(bool),
    GuardCodeChanged(String),
    Submit,
    SubmitGuardCode,
    ContinueWithSavedSession,
    UseDifferentAccount,
    // Internal - the mock flow's steps, scheduled by `update` and never
    // constructed by the view.
    StepConnected,
    StepCredentialsAccepted { needs_guard: bool },
    StepGuardAccepted,
    StepLoggedOn,
}

/// What `update` hands back to `app.rs` for the one thing this screen
/// can't resolve on its own: finishing means switching screens.
pub enum Outcome {
    None,
    LoggedIn { account: Account, remember: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Nothing entered yet, or a previous attempt failed - the form is
    /// editable and a submit is possible.
    Idle,
    Connecting,
    SigningIn,
    AwaitingGuardCode,
    VerifyingGuard,
    FinishingLogon,
}

impl Step {
    fn is_busy(&self) -> bool {
        !matches!(self, Step::Idle | Step::AwaitingGuardCode)
    }

    fn label(&self) -> &'static str {
        match self {
            Step::Idle | Step::AwaitingGuardCode => "",
            Step::Connecting => "Verbinden met Steam...",
            Step::SigningIn => "Aanmelden...",
            Step::VerifyingGuard => "Code verifiëren...",
            Step::FinishingLogon => "Sessie starten...",
        }
    }
}

pub struct State {
    account_name: String,
    password: String,
    remember_me: bool,
    guard_code: String,
    step: Step,
    error: Option<String>,
    /// A session [`token_store::load`] found at boot - offered as a
    /// one-click "continue as" shortcut instead of the full form.
    saved_session: Option<CachedSession>,
}

impl State {
    /// Whether any mock network step is in flight - `app.rs` uses this to
    /// decide whether the spinner needs a continuous frame subscription.
    pub fn is_busy(&self) -> bool {
        self.step.is_busy()
    }

    pub fn new(saved_session: Option<CachedSession>) -> Self {
        Self {
            account_name: String::new(),
            password: String::new(),
            remember_me: saved_session.is_some(),
            guard_code: String::new(),
            step: Step::Idle,
            error: None,
            saved_session,
        }
    }

    pub fn update(&mut self, message: Message) -> (Task<Message>, Outcome) {
        match message {
            Message::AccountNameChanged(v) => {
                self.account_name = v;
                (Task::none(), Outcome::None)
            }
            Message::PasswordChanged(v) => {
                self.password = v;
                (Task::none(), Outcome::None)
            }
            Message::RememberMeToggled(v) => {
                self.remember_me = v;
                (Task::none(), Outcome::None)
            }
            Message::GuardCodeChanged(v) => {
                self.guard_code = v;
                (Task::none(), Outcome::None)
            }
            Message::UseDifferentAccount => {
                self.saved_session = None;
                self.remember_me = false;
                (Task::none(), Outcome::None)
            }
            Message::Submit => {
                if self.account_name.trim().is_empty() || self.password.is_empty() {
                    self.error = Some("Vul een gebruikersnaam en wachtwoord in.".to_string());
                    return (Task::none(), Outcome::None);
                }
                self.error = None;
                self.step = Step::Connecting;
                (after_delay(Message::StepConnected), Outcome::None)
            }
            Message::StepConnected => {
                self.step = Step::SigningIn;
                (after_delay(mock_credentials_result(&self.account_name)), Outcome::None)
            }
            Message::StepCredentialsAccepted { needs_guard } => {
                if needs_guard {
                    self.step = Step::AwaitingGuardCode;
                } else {
                    self.step = Step::FinishingLogon;
                    return (after_delay(Message::StepLoggedOn), Outcome::None);
                }
                (Task::none(), Outcome::None)
            }
            Message::SubmitGuardCode => {
                if self.guard_code.trim().len() < 5 {
                    self.error = Some("Voer de 5-tekens Steam Guard-code in.".to_string());
                    return (Task::none(), Outcome::None);
                }
                self.error = None;
                self.step = Step::VerifyingGuard;
                (after_delay(Message::StepGuardAccepted), Outcome::None)
            }
            Message::StepGuardAccepted => {
                self.step = Step::FinishingLogon;
                (after_delay(Message::StepLoggedOn), Outcome::None)
            }
            Message::StepLoggedOn => {
                self.step = Step::Idle;
                let account = Account {
                    persona_name: MOCK_PERSONA.to_string(),
                    steam_id: MOCK_STEAM_ID,
                };
                (
                    Task::none(),
                    Outcome::LoggedIn {
                        account,
                        remember: self.remember_me,
                    },
                )
            }
            Message::ContinueWithSavedSession => {
                let Some(saved) = self.saved_session.clone() else {
                    return (Task::none(), Outcome::None);
                };
                self.step = Step::FinishingLogon;
                let account = Account {
                    persona_name: saved.persona_name,
                    steam_id: saved.login.steam_id,
                };
                (
                    Task::none(),
                    Outcome::LoggedIn {
                        account,
                        remember: true,
                    },
                )
            }
        }
    }

    pub fn view(&self, tokens: Tokens) -> Element<'_, Message> {
        let card: Element<'_, Message> = if let Some(saved) = &self.saved_session {
            saved_session_card(saved, self.step.is_busy(), tokens)
        } else {
            credentials_card(self, self.step.is_busy(), tokens)
        };

        let framed = container(card)
            .padding(32)
            .max_width(400)
            .style(move |_t: &iced::Theme| iced::widget::container::Style {
                background: Some(iced::Background::Color(theme::SURFACE_CONTAINER)),
                border: iced::Border { color: theme::OUTLINE_VARIANT, width: 1.0, radius: 24.0.into() },
                shadow: theme::floating_shadow(),
                ..iced::widget::container::Style::default()
            });

        container(framed)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(login_backdrop(tokens))
            .into()
    }
}

/// The reference's login background is a soft `radial-gradient` of the
/// current accent's primary tone (9% alpha) glowing from top-center,
/// over near-black - not a neutral grey. iced's gradients are linear
/// only (no radial), so this approximates it as a top-to-bottom fade
/// from that same accent tint down to the plain backdrop color, which
/// keeps the "colored glow behind the card" read without the geometry.
fn login_backdrop(tokens: Tokens) -> impl Fn(&iced::Theme) -> iced::widget::container::Style {
    move |_theme| {
        use iced::gradient::Linear;
        use iced::{Background, Gradient, Radians};
        let glow = theme::mix(tokens.primary(), theme::BACKDROP, 0.09);
        iced::widget::container::Style {
            background: Some(Background::Gradient(Gradient::Linear(
                Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, glow).add_stop(0.65, theme::BACKDROP),
            ))),
            text_color: Some(theme::ON_SURFACE),
            ..iced::widget::container::Style::default()
        }
    }
}

fn after_delay(message: Message) -> Task<Message> {
    Task::perform(
        async move {
            tokio::time::sleep(MOCK_STEP_DELAY).await;
        },
        move |()| message.clone(),
    )
}

/// Stands in for `steam_auth::begin_auth_session_via_credentials` +
/// `AuthSession::needs_no_guard`: any account name containing "guard"
/// demos the Steam Guard step, everything else logs straight through -
/// there is no real account to check a password against in this phase.
fn mock_credentials_result(account_name: &str) -> Message {
    let needs_guard = account_name.to_ascii_lowercase().contains("guard");
    Message::StepCredentialsAccepted { needs_guard }
}

fn saved_session_card<'a>(saved: &CachedSession, busy: bool, tokens: Tokens) -> Element<'a, Message> {
    let initial = saved.persona_name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string());

    let status_line: Element<'_, Message> = if busy {
        row![Spinner::new(16.0, tokens.primary()).view(), text("Aanmelden...").size(13)]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
    } else {
        row![
            container(theme::space(Length::Fixed(7.0), Length::Fixed(7.0))).style(move |_t: &iced::Theme| {
                iced::widget::container::Style {
                    background: Some(iced::Background::Color(theme::SUCCESS)),
                    border: iced::Border { radius: 4.0.into(), ..iced::Border::default() },
                    ..iced::widget::container::Style::default()
                }
            }),
            text("Online").size(13).style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };

    column![
        avatar::avatar(&initial, 72.0, Presence::Online, tokens),
        text(format!("Welkom terug, {}", saved.persona_name)).size(19).font(iced::Font {
            weight: iced::font::Weight::Bold,
            ..iced::Font::DEFAULT
        }),
        status_line,
        theme::space(Length::Shrink, Length::Fixed(8.0)),
        button(text(if busy { "Bezig..." } else { "Doorgaan" }).size(15))
            .width(Length::Fill)
            .padding(14)
            .on_press_maybe((!busy).then_some(Message::ContinueWithSavedSession))
            .style(theme::button_style::filled(tokens)),
        button(text("Een ander account gebruiken").size(13)).on_press_maybe((!busy).then_some(Message::UseDifferentAccount)).style(
            theme::button_style::text(tokens)
        ),
    ]
    .spacing(12)
    .align_x(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn credentials_card<'a>(state: &'a State, busy: bool, tokens: Tokens) -> Element<'a, Message> {
    let mark = container(
        icon(icons::LIBRARY, 20.0, move |_t| tokens.on_primary()),
    )
    .width(Length::Fixed(44.0))
    .height(Length::Fixed(44.0))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(move |_t: &iced::Theme| iced::widget::container::Style {
        background: Some(iced::Background::Color(tokens.primary_container())),
        border: iced::Border { radius: 14.0.into(), ..iced::Border::default() },
        ..iced::widget::container::Style::default()
    });

    let title = column![mark, text("Aanmelden bij RustySteam").size(19).font(iced::Font {
        weight: iced::font::Weight::Bold,
        ..iced::Font::DEFAULT
    })]
    .spacing(14)
    .align_x(Alignment::Start);

    let mut form = column![title].spacing(16).width(Length::Fill);

    if state.step == Step::AwaitingGuardCode {
        form = form.push(
            text("Voer de Steam Guard-code in die naar je e-mail of Authenticator is gestuurd.")
                .size(13)
                .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        );
        form = form.push(
            text_input("C O D E", &state.guard_code)
                .on_input(Message::GuardCodeChanged)
                .on_submit(Message::SubmitGuardCode)
                .padding(14)
                .style(theme::input_style::code(tokens)),
        );
        form = form.push(busy_button(busy, "Bevestigen", Message::SubmitGuardCode, tokens));
    } else {
        form = form.push(
            text_input("Gebruikersnaam", &state.account_name)
                .on_input(Message::AccountNameChanged)
                .padding(14)
                .style(theme::input_style::normal(tokens)),
        );
        form = form.push(
            text_input("Wachtwoord", &state.password)
                .secure(true)
                .on_input(Message::PasswordChanged)
                .on_submit(Message::Submit)
                .padding(14)
                .style(theme::input_style::normal(tokens)),
        );
        form = form.push(
            checkbox(state.remember_me)
                .label("Onthoud mij op deze computer")
                .on_toggle(Message::RememberMeToggled)
                .text_size(13)
                .style(theme::checkbox_style(tokens)),
        );
        form = form.push(busy_button(
            busy,
            if busy { state.step.label() } else { "Aanmelden" },
            Message::Submit,
            tokens,
        ));
    }

    if let Some(error) = &state.error {
        form = form.push(
            container(
                row![
                    icon(icons::WARNING, 14.0, theme::color::danger),
                    text(error.clone()).size(12).style(|t: &iced::Theme| {
                        iced::widget::text::Style { color: Some(theme::color::danger(t)) }
                    }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .style(theme::chip_style(theme::Role::Danger, tokens)),
        );
    }

    form.align_x(Alignment::Start).into()
}

/// A full-width filled button that swaps its label for a spinner + status
/// text while busy, and disables itself the same way either way.
fn busy_button<'a>(busy: bool, idle_label: &'static str, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    let content: Element<'_, Message> = if busy {
        row![Spinner::new(15.0, tokens.on_primary()).view(), text(idle_label).size(14)]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
    } else {
        text(idle_label).size(14).into()
    };

    button(content)
        .width(Length::Fill)
        .padding(14)
        .on_press_maybe((!busy).then_some(on_press))
        .style(theme::button_style::filled(tokens))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use steam_auth::StoredLogin;

    fn submitted(account_name: &str, password: &str) -> State {
        let mut state = State::new(None);
        let _ = state.update(Message::AccountNameChanged(account_name.to_string()));
        let _ = state.update(Message::PasswordChanged(password.to_string()));
        let (_, outcome) = state.update(Message::Submit);
        assert!(matches!(outcome, Outcome::None));
        state
    }

    #[test]
    fn empty_credentials_are_rejected_before_any_step_starts() {
        let mut state = State::new(None);
        let (_, outcome) = state.update(Message::Submit);
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::Idle);
        assert!(state.error.is_some());
    }

    #[test]
    fn a_normal_account_name_skips_steam_guard() {
        let mut state = submitted("tester", "hunter2");
        assert_eq!(state.step, Step::Connecting);

        // `StepConnected` only advances to the "signing in" step and
        // schedules the mock credentials check - it doesn't resolve the
        // whole flow synchronously, same as the real async chain won't.
        let (_, outcome) = state.update(Message::StepConnected);
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::SigningIn);

        let (_, outcome) = state.update(Message::StepCredentialsAccepted { needs_guard: false });
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::FinishingLogon);

        let (_, outcome) = state.update(Message::StepLoggedOn);
        assert!(matches!(outcome, Outcome::LoggedIn { remember: false, .. }));
        assert_eq!(state.step, Step::Idle);
    }

    #[test]
    fn an_account_name_containing_guard_walks_the_steam_guard_step() {
        let mut state = submitted("guard-account", "hunter2");

        let (_, outcome) = state.update(Message::StepConnected);
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::SigningIn);

        let (_, outcome) = state.update(Message::StepCredentialsAccepted { needs_guard: true });
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::AwaitingGuardCode);

        // A too-short code is rejected without advancing the step.
        let _ = state.update(Message::GuardCodeChanged("12".to_string()));
        let (_, outcome) = state.update(Message::SubmitGuardCode);
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::AwaitingGuardCode);
        assert!(state.error.is_some());

        let _ = state.update(Message::GuardCodeChanged("ABCDE".to_string()));
        let (_, outcome) = state.update(Message::SubmitGuardCode);
        assert!(matches!(outcome, Outcome::None));
        assert_eq!(state.step, Step::VerifyingGuard);

        let _ = state.update(Message::StepGuardAccepted);
        assert_eq!(state.step, Step::FinishingLogon);

        // `submitted()` never toggles "remember me" - that threading is its
        // own test below - so the outcome here carries the default (off).
        let (_, outcome) = state.update(Message::StepLoggedOn);
        assert!(matches!(outcome, Outcome::LoggedIn { remember: false, .. }));
    }

    #[test]
    fn remember_me_is_carried_through_into_the_logged_in_outcome() {
        let mut state = State::new(None);
        let _ = state.update(Message::RememberMeToggled(true));
        let _ = state.update(Message::AccountNameChanged("tester".to_string()));
        let _ = state.update(Message::PasswordChanged("hunter2".to_string()));
        let _ = state.update(Message::Submit);
        let _ = state.update(Message::StepConnected);
        let _ = state.update(Message::StepCredentialsAccepted { needs_guard: false });
        let (_, outcome) = state.update(Message::StepLoggedOn);
        assert!(matches!(outcome, Outcome::LoggedIn { remember: true, .. }));
    }

    fn sample_cached_session(steam_id: u64) -> CachedSession {
        CachedSession {
            login: StoredLogin {
                account_name: "tester".to_string(),
                steam_id,
                refresh_token: "token".to_string(),
                guard_data: None,
                saved_at: 0,
            },
            persona_name: "Tester".to_string(),
        }
    }

    #[test]
    fn continuing_with_a_saved_session_logs_in_without_the_form() {
        let saved = sample_cached_session(123);
        let mut state = State::new(Some(saved));
        let (_, outcome) = state.update(Message::ContinueWithSavedSession);
        match outcome {
            Outcome::LoggedIn { account, remember } => {
                assert_eq!(account.steam_id, 123);
                assert!(remember);
            }
            Outcome::None => panic!("expected a LoggedIn outcome"),
        }
    }

    #[test]
    fn use_a_different_account_drops_the_saved_session() {
        let saved = sample_cached_session(123);
        let mut state = State::new(Some(saved));
        let _ = state.update(Message::UseDifferentAccount);
        assert!(state.saved_session.is_none());
        assert!(!state.remember_me);
    }
}
