//! Settings screen: account, appearance (accent color), downloads (install
//! folder + speed limit) and an about card. The scrollable wraps the whole
//! padded column, so the scrollbar sits at the right edge of the pane like
//! in the reference instead of inside the padding.

use iced::widget::{column, container, responsive, row, scrollable, text};
use iced::{Alignment, Element, Length, Theme};

pub use steam_backend::SpeedLimit;

use crate::data::model::{Account, SpeedSchedule};
use crate::icons::{self, icon};
use crate::theme::{self, Accent, Tokens};
use crate::update;
use crate::widgets::avatar::{self, Presence};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::Pop;
use crate::widgets::switch::Switch;

#[derive(Debug, Clone)]
pub enum Message {
    RememberToggled(bool),
    SignOutRequested,
    AccentChanged(Accent),
    SpeedLimitChanged(SpeedLimit),
    /// The lower speed limit during a time window changed.
    SpeedScheduleChanged(SpeedSchedule),
    DirEditRequested,
    MinimizeToTrayToggled(bool),
    StartWithWindowsToggled(bool),
    DeveloperModeToggled(bool),
    ClearCacheRequested,
    /// Ask GitHub for the latest RustySteam release.
    CheckUpdateRequested,
    /// Open the download of the newer installer (or the release page).
    InstallUpdateRequested,
    /// Open the GitHub releases page.
    OpenReleasesRequested,
    /// Open a new GitHub issue with the version filled in.
    ReportBugRequested,
    /// Open the folder with the log files.
    OpenLogsRequested,
}

#[allow(clippy::too_many_arguments)] // a view function takes every piece of screen state directly.
pub fn view<'a>(
    account: &'a Account,
    remember: bool,
    accent: Accent,
    speed_limit: SpeedLimit,
    speed_schedule: SpeedSchedule,
    install_dir: &'a str,
    minimize_to_tray: bool,
    start_with_windows: bool,
    developer_mode: bool,
    update: &'a update::State,
    tokens: Tokens,
) -> Element<'a, Message> {
    // Rebuild with the real width: two columns once the window is wide
    // enough, one column otherwise (same as the windowed layout).
    responsive(move |size| {
        page(
            account,
            remember,
            accent,
            speed_limit,
            speed_schedule,
            install_dir,
            minimize_to_tray,
            start_with_windows,
            developer_mode,
            update,
            tokens,
            size.width >= 1280.0,
        )
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn page<'a>(
    account: &'a Account,
    remember: bool,
    accent: Accent,
    speed_limit: SpeedLimit,
    speed_schedule: SpeedSchedule,
    install_dir: &'a str,
    minimize_to_tray: bool,
    start_with_windows: bool,
    developer_mode: bool,
    update: &'a update::State,
    tokens: Tokens,
    wide: bool,
) -> Element<'a, Message> {
    let head = container(
        column![
            text("Settings")
                .size(24)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Account, appearance and downloads")
                .size(13)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(3),
    )
    .width(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 12.0, 28.0));

    // -- Account -----------------------------------------------------------
    let sign_out = AnimatedButton::new(text("Sign out").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::SignOutRequested)
        .style(theme::button_style::tonal(tokens));
    let account_row: Element<'a, Message> = row![
        avatar::avatar::<Message>(&account.initial(), 48.0, Presence::Online, tokens),
        column![
            text(account.persona_name.clone())
                .size(15)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text(account.steam_id_label())
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(1)
        .width(Length::Fill),
        sign_out,
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .into();
    let remember_row: Element<'a, Message> = row![
        column![
            text("Remember session")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Sign in again quickly on this device. You do not need to enter your password and code again.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(remember, tokens).on_toggle(Message::RememberToggled(!remember)),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let account_card = card(
        column![
            card_title("Account"),
            container(account_row).padding(theme::padding4(0.0, 0.0, 16.0, 0.0)),
            divider(),
            container(remember_row).padding(theme::padding4(14.0, 0.0, 2.0, 0.0)),
        ]
        .spacing(0),
    );

    // -- Appearance ----------------------------------------------------------
    let swatches: Vec<Element<'a, Message>> = Accent::ALL
        .iter()
        .map(|&option| {
            let selected = option == accent;
            let swatch_tokens = Tokens { accent: option };
            let dot_color = swatch_tokens.primary();
            let ink = swatch_tokens.on_primary();
            // Always present so the check springs in when the swatch is picked.
            let check_icon: Element<'a, Message> = Pop::new(icon(icons::CHECK, 20.0, move |_t| ink), selected).into();
            let dot_inner = container(
                container(check_icon)
                .width(Length::Fixed(40.0))
                .height(Length::Fixed(40.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(dot_color)),
                    border: iced::Border { radius: 20.0.into(), ..iced::Border::default() },
                    ..container::Style::default()
                }),
            )
            .padding(3)
            .style(move |_t: &Theme| container::Style {
                border: iced::Border {
                    color: if selected { theme::ON_SURFACE } else { iced::Color::TRANSPARENT },
                    width: 2.0,
                    radius: 24.0.into(),
                },
                ..container::Style::default()
            });
            let label = text(option.label()).size(12).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            });
            AnimatedButton::new(
                column![dot_inner, label].spacing(7).align_x(Alignment::Center),
            )
            .padding(theme::padding4(2.0, 2.0, 2.0, 2.0))
            .clip_radius(14.0)
            .hover_scale(1.06)
            .on_press(Message::AccentChanged(option))
            .style(theme::button_style::swatch)
            .into()
        })
        .collect();
    let accent_row = FlowRow::new(swatches, 18.0).line_spacing(14.0).width(Length::Fill);
    let appearance_card = card(
        column![
            card_title("Appearance"),
            row_title("Accent color"),
            row_sub("Colors buttons, selections and the progress bar."),
            container(accent_row).padding(theme::padding4(14.0, 2.0, 2.0, 2.0)),
        ]
        .spacing(0),
    );

    // -- Downloads -----------------------------------------------------------
    let dir_field = container(
        row![
            icon(icons::FOLDER, 18.0, theme::color::muted),
            text(install_dir.to_string())
                .size(13)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(48.0))
    .padding(theme::padding4(0.0, 14.0, 0.0, 14.0))
    .align_y(Alignment::Center)
    .style(|_t: &Theme| container::Style {
        background: Some(iced::Background::Color(theme::SURFACE_LOW)),
        border: iced::Border { color: theme::OUTLINE_VARIANT, width: 1.0, radius: 12.0.into() },
        ..container::Style::default()
    });
    let edit_dir = AnimatedButton::new(text("Change").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::DirEditRequested)
        .style(theme::button_style::tonal(tokens));
    let dir_row = row![container(dir_field).width(Length::Fill), edit_dir].spacing(10).align_y(Alignment::Center);

    let segments: Vec<Element<'a, Message>> = SpeedLimit::ALL
        .iter()
        .enumerate()
        .map(|(i, &limit)| {
            let selected = limit == speed_limit;
            let pos = match (i, SpeedLimit::ALL.len()) {
                (_, 1) => theme::button_style::SegPos::Only,
                (0, _) => theme::button_style::SegPos::First,
                (n, total) if n + 1 == total => theme::button_style::SegPos::Last,
                _ => theme::button_style::SegPos::Middle,
            };
            AnimatedButton::new(
                text(limit.label())
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            )
            .padding(theme::padding4(10.0, 18.0, 10.0, 18.0))
            .clip_radius(match pos {
                theme::button_style::SegPos::First => iced::border::Radius { top_left: theme::PILL, bottom_left: theme::PILL, top_right: 0.0, bottom_right: 0.0 },
                theme::button_style::SegPos::Last => iced::border::Radius { top_right: theme::PILL, bottom_right: theme::PILL, top_left: 0.0, bottom_left: 0.0 },
                theme::button_style::SegPos::Only => theme::PILL.into(),
                theme::button_style::SegPos::Middle => 0.0.into(),
            })
            .on_press(Message::SpeedLimitChanged(limit))
            .style(theme::button_style::segmented(pos, selected, tokens))
            .into()
        })
        .collect();
    let segmented = container(
        container(row(segments).spacing(0))
            .clip(true)
            .style(|_t: &Theme| container::Style {
                border: iced::Border { color: theme::OUTLINE, width: 1.0, radius: theme::PILL.into() },
                ..container::Style::default()
            }),
    )
    .padding(theme::padding4(12.0, 0.0, 0.0, 0.0));

    // Speed schedule: a lower limit during a chosen window of the day.
    let schedule = speed_schedule;
    let schedule_toggle: Element<'a, Message> = row![
        column![
            text("Lower limit on a schedule")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Use a lower download limit during a time window, for example at night. Hours are local time and the window can run past midnight.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(schedule.enabled, tokens).on_toggle(Message::SpeedScheduleChanged(SpeedSchedule {
            enabled: !schedule.enabled,
            ..schedule
        })),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let mut schedule_rows: Vec<Element<'a, Message>> = vec![
        divider_padded(),
        container(schedule_toggle).padding(theme::padding4(0.0, 0.0, 10.0, 0.0)).into(),
    ];
    if schedule.enabled {
        let start_step = |delta: i32| -> SpeedSchedule {
            SpeedSchedule {
                start_hour: ((schedule.start_hour as i32 + delta + 24) % 24) as u8,
                ..schedule
            }
        };
        let end_step = |delta: i32| -> SpeedSchedule {
            SpeedSchedule {
                end_hour: ((schedule.end_hour as i32 + delta + 24) % 24) as u8,
                ..schedule
            }
        };
        let start_minus = AnimatedButton::new(text("−").size(15).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }))
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SpeedScheduleChanged(start_step(-1)))
            .style(theme::button_style::tonal(tokens));
        let start_plus = AnimatedButton::new(text("+").size(15).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }))
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SpeedScheduleChanged(start_step(1)))
            .style(theme::button_style::tonal(tokens));
        let end_minus = AnimatedButton::new(text("−").size(15).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }))
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SpeedScheduleChanged(end_step(-1)))
            .style(theme::button_style::tonal(tokens));
        let end_plus = AnimatedButton::new(text("+").size(15).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }))
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SpeedScheduleChanged(end_step(1)))
            .style(theme::button_style::tonal(tokens));
        let from_ctl = row![
            text("From").size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            start_minus,
            text(format!("{:02}:00", schedule.start_hour)).size(14).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
            start_plus,
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let to_ctl = row![
            text("To").size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            end_minus,
            text(format!("{:02}:00", schedule.end_hour)).size(14).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
            end_plus,
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut limit_chips: Vec<Element<'a, Message>> = Vec::new();
        for limit in [SpeedLimit::Ten, SpeedLimit::Five] {
            let selected = schedule.limit == limit;
            limit_chips.push(
                AnimatedButton::new(
                    text(limit.label())
                        .size(13)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                )
                .padding(theme::padding4(7.0, 14.0, 7.0, 14.0))
                .clip_radius(theme::PILL)
                .on_press(Message::SpeedScheduleChanged(SpeedSchedule { limit, ..schedule }))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into(),
            );
        }
        schedule_rows.push(
            FlowRow::new(
                vec![
                    container(from_ctl).into(),
                    container(to_ctl).into(),
                    container(row![
                        text("Limit").size(13).style(|t: &Theme| iced::widget::text::Style {
                            color: Some(theme::color::muted(t))
                        }),
                        row(limit_chips).spacing(6).align_y(Alignment::Center),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center))
                    .into(),
                ],
                18.0,
            )
            .line_spacing(10.0)
            .width(Length::Fill)
            .into(),
        );
        if schedule.start_hour == schedule.end_hour {
            schedule_rows.push(
                text("The start and end hour are the same, so the schedule is off.")
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .into(),
            );
        } else {
            schedule_rows.push(
                text(format!(
                    "Between {:02}:00 and {:02}:00 the speed limit is at most {}.",
                    schedule.start_hour,
                    schedule.end_hour,
                    schedule.limit.label()
                ))
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
            );
        }
    }
    let schedule_col = container(column(schedule_rows).spacing(8).width(Length::Fill)).padding(theme::padding4(10.0, 0.0, 0.0, 0.0));

    let downloads_children: Vec<Element<'a, Message>> = vec![
        card_title("Downloads"),
        row_title("Install folder"),
        container(dir_row).padding(theme::padding4(10.0, 0.0, 4.0, 0.0)).into(),
        divider_padded(),
        column![
            row_title("Speed limit"),
            row_sub("Limit the download speed. The choice applies at once."),
        ]
        .spacing(0)
        .into(),
        segmented.into(),
        schedule_col.into(),
    ];
    let downloads_card = card(column(downloads_children).spacing(0));

    // -- Window & startup -----------------------------------------------------
    let minimize_row: Element<'a, Message> = row![
        column![
            text("Minimize to tray")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("The close button hides RustySteam to the tray. Click the tray icon to open it again.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(minimize_to_tray, tokens).on_toggle(Message::MinimizeToTrayToggled(!minimize_to_tray)),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let startup_row: Element<'a, Message> = row![
        column![
            text("Start with Windows")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("RustySteam opens automatically when you sign in to Windows.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(start_with_windows, tokens).on_toggle(Message::StartWithWindowsToggled(!start_with_windows)),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let system_card = card(
        column![
            card_title("Window & startup"),
            container(minimize_row).padding(theme::padding4(0.0, 0.0, 14.0, 0.0)),
            divider(),
            container(startup_row).padding(theme::padding4(14.0, 0.0, 2.0, 0.0)),
        ]
        .spacing(0),
    );

    // -- Cache ---------------------------------------------------------------
    let clear_cache = AnimatedButton::new(text("Clear cache").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::ClearCacheRequested)
        .style(theme::button_style::tonal(tokens));
    let cache_row: Element<'a, Message> = row![
        column![
            text("Downloaded covers and game info")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("RustySteam stores cover art, game info, icons and Store images so they load fast. Clearing them frees disk space; they are downloaded again when needed.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        clear_cache,
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let cache_card = card(column![card_title("Cache"), cache_row].spacing(0));

    // -- Developer -----------------------------------------------------------
    let developer_row: Element<'a, Message> = row![
        column![
            text("Developer mode")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Shows the Unlock and Lock buttons on achievements. A change is saved to your real Steam account at once and changes your progress. Keep this off for normal use.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(developer_mode, tokens).on_toggle(Message::DeveloperModeToggled(!developer_mode)),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let developer_card = card(column![card_title("Developer"), developer_row].spacing(0));

    // -- About -------------------------------------------------------------
    let (update_text, update_note) = match update {
        update::State::Idle => ("Not checked yet".to_string(), None),
        update::State::Checking => ("Checking for updates…".to_string(), None),
        update::State::UpToDate => ("You have the newest version.".to_string(), None),
        update::State::Available(info) => (
            format!("Version {} is available.", info.version),
            Some(if info.installer_url.is_some() {
                "Download the installer and run it. Your games and settings stay.".to_string()
            } else {
                "Open the release page to download it.".to_string()
            }),
        ),
        update::State::Failed(message) => (format!("Check failed: {message}"), None),
    };
    let about_rows: Vec<Element<'a, Message>> = vec![
        over_row("Version", format!("{} · work in progress", update::CURRENT_VERSION)),
        over_row("Updates", update_text),
        over_row("UI toolkit", "iced 0.14 · Material 3 Dark"),
        over_row("Steam backend", "Real connection, sign-in, library, installs, cloud and achievements"),
        over_row("This app", "Native app with real Steam data"),
    ];
    let checking = matches!(update, update::State::Checking);
    let mut about_buttons: Vec<Element<'a, Message>> = Vec::new();
    if matches!(update, update::State::Available(_)) {
        about_buttons.push(
            AnimatedButton::new(text("Download update").size(14).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::InstallUpdateRequested)
            .style(theme::button_style::filled(tokens))
            .into(),
        );
    }
    let check_button = AnimatedButton::new(text("Check for updates").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if checking { None } else { Some(Message::CheckUpdateRequested) })
        .disabled(checking)
        .style(theme::button_style::tonal(tokens));
    about_buttons.push(check_button.into());
    about_buttons.push(
        AnimatedButton::new(text("Open releases page").size(14))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenReleasesRequested)
            .style(theme::button_style::tonal(tokens))
            .into(),
    );
    about_buttons.push(
        AnimatedButton::new(text("Report a bug").size(14))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::ReportBugRequested)
            .style(theme::button_style::tonal(tokens))
            .into(),
    );
    about_buttons.push(
        AnimatedButton::new(text("Open logs folder").size(14))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenLogsRequested)
            .style(theme::button_style::tonal(tokens))
            .into(),
    );
    let mut about_column = column![card_title("About"), column(about_rows).spacing(0)];
    if let Some(note) = update_note {
        about_column = about_column.push(
            container(
                text(note)
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .width(Length::Fill),
            )
            .padding(theme::padding4(8.0, 0.0, 0.0, 0.0)),
        );
    }
    about_column = about_column.push(
        container(FlowRow::new(about_buttons, 8.0).line_spacing(8.0).width(Length::Fill))
            .padding(theme::padding4(12.0, 0.0, 0.0, 0.0)),
    );
    let about_card = card(about_column.spacing(0));

    let cards: Element<'a, Message> = if wide {
        row![
            column![account_card, appearance_card, downloads_card, about_card]
                .spacing(14)
                .width(Length::Fill),
            column![system_card, cache_card, developer_card]
                .spacing(14)
                .width(Length::Fill),
        ]
        .spacing(18)
        .width(Length::Fill)
        .into()
    } else {
        column![account_card, appearance_card, downloads_card, system_card, cache_card, developer_card, about_card]
            .spacing(14)
            .width(Length::Fill)
            .into()
    };
    let content = container(cards)
        .width(Length::Fill)
        .max_width(if wide { 1680.0 } else { 760.0 });

    let scroll = scrollable(
        container(content)
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 38.0, 32.0, 28.0))
            .align_x(if wide { Alignment::Center } else { Alignment::Start }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    column![head, scroll].width(Length::Fill).height(Length::Fill).into()
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(theme::padding4(20.0, 22.0, 18.0, 22.0))
        .style(theme::surface::card)
        .into()
}

fn card_title<'a>(label: &'static str) -> Element<'a, Message> {
    container(
        text(label)
            .size(16)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
    )
    .padding(theme::padding4(0.0, 0.0, 12.0, 0.0))
    .into()
}

fn row_title<'a>(label: &'static str) -> Element<'a, Message> {
    text(label)
        .size(14)
        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
        .into()
}

fn row_sub<'a>(label: &'static str) -> Element<'a, Message> {
    container(
        text(label)
            .size(12)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .width(Length::Fill),
    )
    .padding(theme::padding4(2.0, 0.0, 0.0, 0.0))
    .into()
}

fn divider<'a>() -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider)
        .into()
}

fn divider_padded<'a>() -> Element<'a, Message> {
    container(divider())
        .padding(theme::padding4(8.0, 0.0, 6.0, 0.0))
        .into()
}

fn over_row<'a>(label: &'static str, value: impl Into<String>) -> Element<'a, Message> {
    let value: String = value.into();
    container(
        row![
            text(label).size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            theme::space(Length::Fill, Length::Shrink),
            text(value).size(13).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(9.0, 0.0, 9.0, 0.0))
    .into()
}
