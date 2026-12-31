use iced::widget::{column, container, responsive, row, scrollable, slider, text, text_input};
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

    StoreCountryToggled,

    StoreCountrySelected(String),

    SpeedScheduleChanged(SpeedSchedule),

    CmProxyChanged(String),

    CmDirectCidrsChanged(String),

    CmNetworkSave,
    DirEditRequested,
    MinimizeToTrayToggled(bool),
    StartWithWindowsToggled(bool),

    ReadOnlyToggled(bool),

    DeveloperModeToggled(bool),
    AdvancedToggled(bool),
    OpenProfileRequested,
    ClearCacheRequested,

    ExportDiagnosticsRequested,

    CheckUpdateRequested,

    InstallUpdateRequested,

    OpenReleasesRequested,

    ReportBugRequested,

    OpenLogsRequested,
}

#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    account: &'a Account,
    avatar_path: Option<&'a std::path::Path>,
    remember: bool,
    accent: Accent,
    store_country: &'a str,
    store_country_open: bool,
    speed_limit: SpeedLimit,
    speed_schedule: SpeedSchedule,
    cm_proxy: &'a str,
    cm_direct_cidrs: &'a str,
    cm_error: Option<&'a str>,
    install_dir: &'a str,
    minimize_to_tray: bool,
    start_with_windows: bool,
    read_only: bool,
    developer_mode: bool,
    advanced: bool,
    update: &'a update::State,
    tokens: Tokens,
) -> Element<'a, Message> {
    responsive(move |size| {
        page(
            account,
            avatar_path,
            remember,
            accent,
            store_country,
            store_country_open,
            speed_limit,
            speed_schedule,
            cm_proxy,
            cm_direct_cidrs,
            cm_error,
            install_dir,
            minimize_to_tray,
            start_with_windows,
            read_only,
            developer_mode,
            advanced,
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
    avatar_path: Option<&'a std::path::Path>,
    remember: bool,
    accent: Accent,
    store_country: &'a str,
    store_country_open: bool,
    speed_limit: SpeedLimit,
    speed_schedule: SpeedSchedule,
    cm_proxy: &'a str,
    cm_direct_cidrs: &'a str,
    cm_error: Option<&'a str>,
    install_dir: &'a str,
    minimize_to_tray: bool,
    start_with_windows: bool,
    read_only: bool,
    developer_mode: bool,
    advanced: bool,
    update: &'a update::State,
    tokens: Tokens,
    wide: bool,
) -> Element<'a, Message> {
    let advanced_icon = if advanced { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
    let advanced_button = AnimatedButton::new(
        row![
            icon(icons::SETTINGS, 16.0, move |_t: &Theme| advanced_icon),
            text(if advanced { "Hide advanced settings" } else { "Advanced settings" })
                .size(13)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::AdvancedToggled(!advanced))
    .style(theme::button_style::tonal(tokens));
    let head = container(
        row![
            column![
                text("Settings")
                    .size(24)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Account, appearance and downloads")
                    .size(13)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(3)
            .width(Length::Fill),
            advanced_button,
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 12.0, 28.0));

    let sign_out = AnimatedButton::new(text("Sign out").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::SignOutRequested)
        .style(theme::button_style::tonal(tokens));
    let account_row: Element<'a, Message> = row![
        avatar::avatar_photo::<Message>(&account.initial(), 48.0, Presence::Online, tokens, avatar_path),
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

    let swatches: Vec<Element<'a, Message>> = Accent::ALL
        .iter()
        .map(|&option| {
            let selected = option == accent;
            let swatch_tokens = Tokens { accent: option };
            let dot_color = swatch_tokens.primary();
            let ink = swatch_tokens.on_primary();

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

    let max_mbps = SpeedLimit::MAX_MBPS;
    let current_mbps = speed_limit.mbps();
    let speed_readout = container(
        text(speed_limit.label())
            .size(14)
            .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT })
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(tokens.primary()) }),
    )
    .padding(theme::padding4(5.0, 12.0, 5.0, 12.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(iced::Background::Color(theme::with_alpha(tokens.primary(), 0.12))),
        border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
        ..container::Style::default()
    });
    let speed_slider = slider(0.0..=max_mbps as f32, current_mbps as f32, move |value: f32| {
        Message::SpeedLimitChanged(SpeedLimit::from_mbps(value.round() as u32))
    })
    .step(1.0_f32)
    .style(theme::slider_style(tokens));
    let speed_scale = row![
        text("Unlimited")
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        theme::space(Length::Fill, Length::Shrink),
        text(format!("{max_mbps} MB/s"))
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let speed_control = column![
        row![
            row_title("Speed limit"),
            theme::space(Length::Fill, Length::Shrink),
            speed_readout,
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
        row_sub("Drag to set the highest download speed, from Unlimited to 100 MB/s. The choice applies at once."),
        container(column![speed_slider, speed_scale].spacing(4).width(Length::Fill))
            .padding(theme::padding4(12.0, 2.0, 2.0, 2.0))
            .width(Length::Fill),
    ]
    .spacing(0)
    .width(Length::Fill);

    let schedule_card = advanced.then(|| download_schedule_card(speed_schedule, tokens));
    let downloads_children: Vec<Element<'a, Message>> = vec![
        card_title("Downloads"),
        row_title("Install folder"),
        container(dir_row).padding(theme::padding4(10.0, 0.0, 4.0, 0.0)).into(),
        divider_padded(),
        speed_control.into(),
    ];
    let downloads_card = card(column(downloads_children).spacing(0));

    let proxy_input = text_input("http://127.0.0.1:8080 or socks5://127.0.0.1:1080", cm_proxy)
        .on_input(Message::CmProxyChanged)
        .on_submit(Message::CmNetworkSave)
        .padding(theme::padding4(12.0, 14.0, 12.0, 14.0))
        .size(13)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));
    let cidr_input = text_input("192.168.0.0/16, 10.0.0.0/8", cm_direct_cidrs)
        .on_input(Message::CmDirectCidrsChanged)
        .on_submit(Message::CmNetworkSave)
        .padding(theme::padding4(12.0, 14.0, 12.0, 14.0))
        .size(13)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));
    let save_connection = AnimatedButton::new(
        text("Save and reconnect").size(13).font(iced::Font {
            weight: iced::font::Weight::Medium,
            ..iced::Font::DEFAULT
        }),
    )
    .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press(Message::CmNetworkSave)
    .style(theme::button_style::filled(tokens));
    let mut connection_children: Vec<Element<'a, Message>> = vec![
        card_title("Steam connection"),
        row_title("Proxy"),
        row_sub("Use this HTTP or SOCKS5 proxy for all Steam traffic: Steam connections, downloads, the Store, Workshop, Cloud saves, artwork and update checks. Leave empty to connect directly."),
        container(proxy_input).padding(theme::padding4(10.0, 0.0, 4.0, 0.0)).into(),
        divider_padded(),
        row_title("Direct IP ranges (CIDR)"),
        row_sub("The Steam connection skips the proxy for these addresses. Downloads, the Store and other web traffic skip it only when they connect to a literal IP address in a range, not a host name. Separate the ranges with commas, for example 192.168.0.0/16."),
        container(cidr_input).padding(theme::padding4(10.0, 0.0, 4.0, 0.0)).into(),
    ];
    if let Some(message) = cm_error {
        connection_children.push(
            container(
                text(message.to_string())
                    .size(12)
                    .width(Length::Fill)
                    .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ERROR) }),
            )
            .padding(theme::padding4(8.0, 0.0, 0.0, 0.0))
            .into(),
        );
    }
    connection_children.push(
        container(
            text("New settings reconnect to Steam when no download or game is running.")
                .size(11)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        )
        .padding(theme::padding4(10.0, 0.0, 8.0, 0.0))
        .into(),
    );
    connection_children.push(
        container(row![theme::space(Length::Fill, Length::Shrink), save_connection])
            .width(Length::Fill)
            .into(),
    );
    let connection_card = card(column(connection_children).spacing(0));

    let current_country = steam_backend::find_store_country(store_country)
        .map(|country| format!("{} · {}", country.name, country.currency))
        .unwrap_or_else(|| store_country.to_string());
    let country_toggle = AnimatedButton::new(
        row![
            text(current_country).size(14).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
            theme::space(Length::Fill, Length::Shrink),
            icon(
                if store_country_open { icons::ARROW_UP } else { icons::ARROW_DOWN },
                18.0,
                theme::color::muted,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 14.0, 10.0, 14.0))
    .clip_radius(12.0)
    .on_press(Message::StoreCountryToggled)
    .style(theme::button_style::tonal(tokens));
    let mut store_children: Vec<Element<'a, Message>> = vec![
        card_title("Store"),
        row_title("Region and currency"),
        row_sub("Prices, discounts and availability come from the Steam Store of this region. The Store text stays in English."),
        container(country_toggle)
            .padding(theme::padding4(12.0, 0.0, 4.0, 0.0))
            .into(),
    ];
    if store_country_open {
        let chips: Vec<Element<'a, Message>> = steam_backend::store_countries()
            .iter()
            .map(|country| {
                let selected = country.code == store_country;
                let label = format!("{} · {}", country.name, country.currency);
                let color = if selected { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
                AnimatedButton::new(text(label).size(12).style(move |_t: &Theme| iced::widget::text::Style {
                    color: Some(color),
                }))
                .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
                .clip_radius(8.0)
                .on_press(Message::StoreCountrySelected(country.code.to_string()))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into()
            })
            .collect();
        let list = scrollable(
            container(FlowRow::new(chips, 6.0).line_spacing(6.0).width(Length::Fill))
                .padding(theme::padding4(8.0, 0.0, 2.0, 0.0)),
        )
        .height(Length::Fixed(220.0))
        .style(theme::scrollable_style);
        store_children.push(list.into());
    }
    let store_card = card(column(store_children).spacing(0));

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

    let read_only_row: Element<'a, Message> = row![
        column![
            text("Read-only mode")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Blocks everything that changes your Steam account or sends data to other people: unlocking achievements, claiming free games, activating product keys, changing your wishlist, subscribing, voting or commenting in the Workshop, chat and group messages, group changes and blocking friends. Downloading, installing, playing, cloud saves and your Steam status keep working. Leave this on unless you mean to change your account.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .width(Length::Fill),
        ]
        .spacing(2)
        .width(Length::Fill),
        Switch::new(read_only, tokens).on_toggle(Message::ReadOnlyToggled(!read_only)),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into();
    let read_only_card = card(column![card_title("Account changes"), read_only_row].spacing(0));

    let developer_row: Element<'a, Message> = row![
        column![
            text("Developer mode")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Shows the Unlock and Lock buttons on achievements. A change is saved to your real Steam account at once and changes your progress. Turning it on asks for confirmation first. This guards against mistakes: anyone who can use this signed-in app can turn it on. Read-only mode stays the separate guard for account changes.")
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

    let (update_text, update_note, update_sha256): (String, Option<String>, Option<String>) = match update {
        update::State::Idle => ("Not checked yet".to_string(), None, None),
        update::State::Checking => ("Checking for updates…".to_string(), None, None),
        update::State::UpToDate => ("You have the newest version.".to_string(), None, None),
        update::State::Available(info) => (
            format!("Version {} is available.", info.version),
            Some(if info.installer_url.is_some() {
                "Download the installer and run it. Your games and settings stay.".to_string()
            } else {
                "Open the release page to download it.".to_string()
            }),
            info.sha256.clone(),
        ),
        update::State::Failed(message) => (format!("Check failed: {message}"), None, None),
    };
    let maker_link = AnimatedButton::new(
        row![
            icon(icons::EXTERNAL, 13.0, move |_t: &Theme| tokens.primary()),
            text("Sala_Lander")
                .size(13)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(1.0, 8.0, 1.0, 8.0))
    .clip_radius(8.0)
    .on_press(Message::OpenProfileRequested)
    .style(theme::button_style::text(tokens));
    let about_rows: Vec<Element<'a, Message>> = vec![
        over_row("Version", update::CURRENT_VERSION.to_string()),
        over_row("Updates", update_text),
        over_row("UI toolkit", "iced 0.14 · Material 3 Dark"),
        over_row_custom("Maker", maker_link.into()),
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
        AnimatedButton::new(text("Export diagnostics").size(14))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::ExportDiagnosticsRequested)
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
    if let Some(sha256) = update_sha256 {
        about_column = about_column.push(
            container(
                text(format!("Installer SHA-256: {sha256}"))
                    .size(11)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .width(Length::Fill),
            )
            .padding(theme::padding4(6.0, 0.0, 0.0, 0.0)),
        );
    }
    about_column = about_column.push(
        container(FlowRow::new(about_buttons, 8.0).line_spacing(8.0).width(Length::Fill))
            .padding(theme::padding4(12.0, 0.0, 0.0, 0.0)),
    );
    let about_card = card(about_column.spacing(0));

    let cards: Element<'a, Message> = if wide {
        let mut left: Vec<Element<'a, Message>> = vec![account_card, appearance_card, downloads_card];
        if let Some(schedule) = schedule_card {
            left.push(schedule);
            left.push(connection_card);
        }
        left.push(about_card);
        let mut right: Vec<Element<'a, Message>> = vec![store_card, system_card, read_only_card];
        if advanced {
            right.push(cache_card);
            right.push(developer_card);
        }
        row![
            column(left).spacing(14).width(Length::Fill),
            column(right).spacing(14).width(Length::Fill),
        ]
        .spacing(18)
        .width(Length::Fill)
        .into()
    } else {
        let mut items: Vec<Element<'a, Message>> = vec![account_card, appearance_card, downloads_card];
        if let Some(schedule) = schedule_card {
            items.push(schedule);
            items.push(connection_card);
        }
        items.extend([store_card, system_card, read_only_card]);
        if advanced {
            items.push(cache_card);
            items.push(developer_card);
        }
        items.push(about_card);
        column(items).spacing(14).width(Length::Fill).into()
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

fn download_schedule_card<'a>(schedule: SpeedSchedule, tokens: Tokens) -> Element<'a, Message> {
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
        let start_minus = step_button(icons::MINUS, tokens, Message::SpeedScheduleChanged(start_step(-1)));
        let start_plus = step_button(icons::PLUS, tokens, Message::SpeedScheduleChanged(start_step(1)));
        let end_minus = step_button(icons::MINUS, tokens, Message::SpeedScheduleChanged(end_step(-1)));
        let end_plus = step_button(icons::PLUS, tokens, Message::SpeedScheduleChanged(end_step(1)));
        let from_ctl = row![
            text("From").size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            start_minus,
            time_label(schedule.start_hour),
            start_plus,
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let to_ctl = row![
            text("To").size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            end_minus,
            time_label(schedule.end_hour),
            end_plus,
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut limit_chips: Vec<Element<'a, Message>> = Vec::new();
        for limit in [SpeedLimit::from_mbps(10), SpeedLimit::from_mbps(5)] {
            let selected = schedule.limit == limit;
            limit_chips.push(
                AnimatedButton::new(
                    container(
                        text(limit.label())
                            .size(13)
                            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fixed(76.0))
                .height(Length::Fixed(34.0))
                .padding(0)
                .clip_radius(theme::PILL)
                .on_press(Message::SpeedScheduleChanged(SpeedSchedule { limit, ..schedule }))
                .style(move |_t: &Theme, _status| iced::widget::button::Style {
                    background: Some(iced::Background::Color(if selected {
                        tokens.secondary_container()
                    } else {
                        theme::SURFACE_HIGH
                    })),
                    text_color: if selected {
                        tokens.on_secondary_container()
                    } else {
                        theme::ON_SURFACE_VARIANT
                    },
                    border: iced::Border { radius: theme::PILL.into(), ..iced::Border::default() },
                    ..iced::widget::button::Style::default()
                })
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

    card(column![card_title("Download schedule"), schedule_col].spacing(0))
}

fn step_button<'a>(glyph: &'static [u8], tokens: Tokens, message: Message) -> Element<'a, Message> {
    let color = tokens.on_secondary_container();
    AnimatedButton::new(
        container(icon(glyph, 18.0, move |_t: &Theme| color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fixed(36.0))
    .height(Length::Fixed(36.0))
    .padding(0)
    .clip_radius(theme::PILL)
    .on_press(message)
    .style(theme::button_style::tonal(tokens))
    .into()
}

fn time_label<'a>(hour: u8) -> Element<'a, Message> {
    container(
        text(format!("{hour:02}:00"))
            .size(14)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
    )
    .width(Length::Fixed(48.0))
    .align_x(Alignment::Center)
    .into()
}

fn over_row_custom<'a>(label: &'static str, value: Element<'a, Message>) -> Element<'a, Message> {
    container(
        row![
            text(label).size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            theme::space(Length::Fill, Length::Shrink),
            value,
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(9.0, 0.0, 9.0, 0.0))
    .into()
}

fn over_row<'a>(label: &'static str, value: impl Into<String>) -> Element<'a, Message> {
    let value: String = value.into();
    let content: Element<'a, Message> = text(value)
        .size(13)
        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
        .into();
    over_row_custom(label, content)
}
