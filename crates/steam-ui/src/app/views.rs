use super::*;
use iced::widget::column;

impl App {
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

    pub(super) fn notifications_panel(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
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

    pub(super) fn body_with_transition(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let target: Element<'_, Message> = match self.screen {
            ScreenKind::Login => self.render_login(tokens),
            ScreenKind::Main => self.render_main(tokens, now),

            ScreenKind::BigPicture => {
                big_picture::view(&self.big_picture, &self.bp_ctx(), tokens, self.window_size).map(Message::BigPicture)
            }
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

            let p = motion::eased(transition.started, VIEW_IN, Curve::EmphDecel, now).clamp(0.0, 1.0);
            Zoom::new(target).scale(0.96 + 0.04 * p).fade(p, bg).into()
        }
    }

    pub(super) fn render_login(&self, tokens: Tokens) -> Element<'_, Message> {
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

    pub(super) fn render_main(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let Some(account) = &self.account else {
            return container(theme::space(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::surface::base)
                .into();
        };
        let sidebar = self.sidebar(tokens, now);
        let content = self.content_area(account, tokens, now);
        let main: Element<'_, Message> = row![sidebar, content].width(Length::Fill).height(Length::Fill).into();
        if self.profile.as_ref().is_some_and(|profile| profile.closing_at.is_none()) {
            let scrim = mouse_area(container(theme::space(Length::Fill, Length::Fill)).width(Length::Fill).height(Length::Fill))
                .on_press(Message::ProfileToggle);
            let scrim = container(scrim)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(iced::Padding::new(0.0).left(236.0));
            return stack![main, scrim].width(Length::Fill).height(Length::Fill).into();
        }
        main
    }

    pub(super) fn content_area<'a>(&'a self, account: &'a Account, tokens: Tokens, now: Instant) -> Element<'a, Message> {
        let new_content = self.nav_content(account, self.nav, tokens, now);
        let Some(vt) = &self.view_transition else {
            return container(new_content).width(Length::Fill).height(Length::Fill).into();
        };
        let elapsed = now.saturating_duration_since(vt.started);
        if elapsed >= VIEW_NAV {
            return container(new_content).width(Length::Fill).height(Length::Fill).into();
        }

        let p = motion::eased(vt.started, VIEW_NAV, Curve::EmphDecel, now).clamp(0.0, 1.0);
        let incoming = Zoom::new(new_content)
            .scale(0.97 + 0.03 * p)
            .fade(p, theme::SURFACE);
        container(incoming).width(Length::Fill).height(Length::Fill).into()
    }

    pub(super) fn nav_content<'a>(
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
            NavDestination::Friends => friends::view(&self.friends, &self.avatar_paths, tokens).map(Message::Friends),
            NavDestination::Screenshots => screenshots::view(&self.screenshots, &self.library, tokens).map(Message::Screenshots),
            NavDestination::Downloads => downloads::view(&self.library, tokens).map(Message::Downloads),
            NavDestination::Settings => {
                settings::view(
                    account,
                    self.avatar_paths.get(&self.my_avatar_url).map(PathBuf::as_path),
                    self.remember_me,
                    self.accent,
                    &self.store_country,
                    self.store_country_open,
                    self.speed_limit,
                    self.speed_schedule,
                    &self.cm_proxy,
                    &self.cm_direct_cidrs,
                    self.cm_error.as_deref(),
                    &self.install_dir,
                    self.minimize_to_tray,
                    self.start_with_windows,
                    self.read_only,
                    self.developer_mode,
                    self.advanced_settings,
                    &self.update,
                    tokens,
                )
                .map(Message::Settings)
            }
        }
    }

    pub(super) fn sidebar(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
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

        let (initial, name) = match &self.account {
            Some(account) => (account.initial(), account.persona_name.clone()),
            None => ("?".to_string(), String::new()),
        };
        let (status_text, status_color, dot_presence) = match self.library.playing() {
            Some(game) => (format!("Playing {}", game.name), theme::SUCCESS, self.presence),
            None => (self.presence.label().to_string(), theme::ON_SURFACE_VARIANT, self.presence),
        };
        let chip_photo = self.avatar_paths.get(&self.my_avatar_url).map(PathBuf::as_path);
        let chip = AnimatedButton::new(
            row![
                avatar::avatar_photo::<Message>(&initial, 34.0, dot_presence, tokens, chip_photo),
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
            if profile.closing_at.is_none() {
                let scrim = mouse_area(
                    container(theme::space(Length::Fill, Length::Fill))
                        .width(Length::Fill)
                        .height(Length::Fill),
                )
                .on_press(Message::ProfileToggle);
                let scrim = container(scrim)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(|_t: &Theme| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.08))),
                        ..container::Style::default()
                    });
                layers.push(scrim.into());
            }
            let t: f32 = match profile.closing_at {
                None => motion::eased(profile.opened_at, SNACK_IN, Curve::EmphDecel, now).clamp(0.0, 1.0),
                Some(closing_at) => {
                    1.0 - motion::eased(closing_at, SNACK_OUT, Curve::EmphAccel, now).clamp(0.0, 1.0)
                }
            };
            let popup = mouse_area(self.profile_popup(tokens, t)).on_press(Message::ProfileNoop);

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

    pub(super) fn profile_popup(&self, tokens: Tokens, reveal: f32) -> Element<'_, Message> {
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for presence in Presence::SELECTABLE {
            let selected = presence == self.presence;
            let dot_color = presence.color();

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
}

pub(super) fn open_browser(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    if url.chars().any(char::is_control) {
        return;
    }
    #[cfg(target_os = "windows")]
    {

        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

pub(super) fn open_folder(path: &str) {
    let path = std::path::PathBuf::from(path);
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

pub(super) fn open_file(path: &str) {
    if path.chars().any(char::is_control) {
        return;
    }
    #[cfg(target_os = "windows")]
    {

        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", path])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

pub(super) fn view_in_progress(started: Instant, now: Instant) -> f32 {
    let elapsed = now.saturating_duration_since(started);
    if elapsed <= VIEW_DELAY {
        return 0.0;
    }
    motion::eased(started + VIEW_DELAY, VIEW_IN, Curve::EmphDecel, now).clamp(0.0, 1.0)
}

pub(super) fn big_picture_key_action(key: &iced::keyboard::Key) -> Option<big_picture::UiAction> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;
    match key {
        Key::Named(Named::ArrowUp) => Some(big_picture::UiAction::Up),
        Key::Named(Named::ArrowDown) => Some(big_picture::UiAction::Down),
        Key::Named(Named::ArrowLeft) => Some(big_picture::UiAction::Left),
        Key::Named(Named::ArrowRight) => Some(big_picture::UiAction::Right),
        Key::Named(Named::Enter) | Key::Named(Named::Space) => Some(big_picture::UiAction::Accept),
        Key::Named(Named::Escape) => Some(big_picture::UiAction::Back),
        Key::Named(Named::Tab) => Some(big_picture::UiAction::NextTab),
        Key::Character(text) => match text.as_str() {
            "x" | "X" => Some(big_picture::UiAction::Secondary),
            "y" | "Y" => Some(big_picture::UiAction::Tertiary),
            "q" | "Q" => Some(big_picture::UiAction::PrevTab),
            "e" | "E" => Some(big_picture::UiAction::NextTab),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn badge<'a>(count: usize, tokens: Tokens) -> Element<'a, Message> {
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

pub(super) fn text_button<'a>(label: &'static str, tokens: Tokens, message: Message) -> AnimatedButton<'a, Message> {
    AnimatedButton::new(text(label).size(14))
        .padding(theme::padding4(10.0, 14.0, 10.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(theme::button_style::text(tokens))
}

pub(super) fn error_text_button<'a>(label: &'static str, message: Message) -> AnimatedButton<'a, Message> {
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

pub(super) fn dialog_icon<'a>(bytes: &'static [u8], error: bool, tokens: Tokens) -> Element<'a, Message> {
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

pub(super) fn dialog_layout<'a>(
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

pub(super) fn rows_block<'a>(rows: Vec<(&'static str, String)>) -> Element<'a, Message> {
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
