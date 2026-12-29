use super::*;
use iced::widget::column;

impl App {
    pub(super) fn dialog_element(&self, tokens: Tokens, now: Instant) -> Option<Element<'_, Message>> {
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

        let padded = container(body).width(Length::Fill).padding(24);
        let revealed = Reveal::new(padded).inset(inset);
        let dialog_width = match &dialog.kind {
            DialogKind::Properties(_) => 620.0,
            DialogKind::DevConfirm => 460.0,
            _ => 430.0,
        };
        let card = container(revealed)
            .width(Length::Fixed(dialog_width))
            .style(theme::surface::dialog);

        let card = mouse_area(card).on_press(Message::DialogNoop);
        let centered = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .padding(24);

        Some(stack![scrim, centered].width(Length::Fill).height(Length::Fill).into())
    }

    pub(super) fn dialog_body(&self, kind: &DialogKind, tokens: Tokens) -> Element<'_, Message> {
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
                    .map(|g| {
                        matches!(g.status, InstallStatus::Updating { .. })
                            || (matches!(g.status, InstallStatus::Paused { .. }) && self.library.has_update(*id))
                    })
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
            DialogKind::DevConfirm => {
                let actions = row![
                    theme::space(Length::Fill, Length::Shrink),
                    text_button("Cancel", tokens, Message::DialogClose),
                    text_button("Turn on developer mode", tokens, Message::DevConfirmAccept)
                        .style(theme::button_style::filled(tokens)),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                dialog_layout(
                    tokens,
                    Some((icons::WARNING, true)),
                    "Turn on developer mode".into(),
                    "Developer mode shows the Unlock and Lock buttons on achievements. Every change is saved to your real Steam account at once and changes your progress. This confirmation only guards against mistakes: anyone who can use this signed-in app can turn it on. Read-only mode stays the separate guard for account changes.".into(),
                    theme::space(Length::Shrink, Length::Shrink).into(),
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

    pub(super) fn properties_general<'a>(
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

    pub(super) fn properties_files<'a>(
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

    pub(super) fn snackbar_element(&self, now: Instant) -> Option<Element<'_, Message>> {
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
