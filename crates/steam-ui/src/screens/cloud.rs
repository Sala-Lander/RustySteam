//! Steam Cloud section of the per-game settings: see what Steam Cloud holds
//! for one game, sync single files or everything, resolve conflicts and open
//! the local save folder.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, row, text};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use crate::data::model::{
    fmt_disk_bytes, AppId, CloudFile, CloudFileAction, CloudFileState, CloudPhase, CloudSnapshot, ConflictChoice, Game,
};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

#[derive(Debug, Clone)]
pub enum Message {
    /// Look again at the selected game (refresh).
    Refresh,
    /// Sync the selected game with the chosen conflict rule.
    SyncNow,
    /// Pick which copy wins when a file changed on both sides.
    ChoiceChanged(ConflictChoice),
    /// Sync one save file: upload it, download it, or delete the cloud copy.
    FileAction { raw_name: String, action: CloudFileAction },
    /// Open a save folder in the file manager.
    OpenFolder(String),
}

/// State of the Cloud saves section while the app runs.
pub struct State {
    pub selected: Option<AppId>,
    pub snapshot: Option<CloudSnapshot>,
    pub choice: ConflictChoice,
}

impl State {
    pub fn new() -> Self {
        Self {
            selected: None,
            snapshot: None,
            choice: ConflictChoice::default(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Pick a game: forgets the snapshot of the previous game.
    pub fn select_game(&mut self, app_id: AppId) {
        if self.selected != Some(app_id) {
            self.selected = Some(app_id);
            self.snapshot = None;
            self.choice = ConflictChoice::default();
        }
    }

    /// Apply a cloud snapshot from the backend. Snapshots for another game
    /// than the selected one are ignored.
    pub fn apply(&mut self, snapshot: CloudSnapshot) {
        if self.selected.is_none() {
            self.selected = Some(snapshot.app_id);
        }
        if self.selected == Some(snapshot.app_id) {
            self.snapshot = Some(snapshot);
        }
    }

    /// The snapshot of the selected game, when it has arrived.
    pub fn current(&self) -> Option<&CloudSnapshot> {
        let selected = self.selected?;
        self.snapshot.as_ref().filter(|snapshot| snapshot.app_id == selected)
    }
}

fn fmt_unix_utc(ts: u64) -> String {
    let secs = ts as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute) = (rem / 3600, (rem % 3600) / 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn size_text(bytes: u64) -> String {
    if bytes == 0 {
        "—".to_string()
    } else {
        fmt_disk_bytes(bytes)
    }
}

/// The Cloud saves section inside the per-game settings.
pub fn view<'a>(state: &State, game: &Game, tokens: Tokens) -> Element<'a, Message> {
    let Some(snapshot) = state.snapshot.as_ref().filter(|snapshot| snapshot.app_id == game.app_id) else {
        return column![
            muted_banner("Steam Cloud saves have not been read yet for this game."),
            container(muted_banner("Open this tab again to look at Steam Cloud.")).padding(theme::padding4(10.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(0)
        .width(Length::Fill)
        .into();
    };

    let busy = snapshot.phase.is_busy();
    let can_sync = snapshot.enabled && !busy && snapshot.pending() > 0;
    let folder = snapshot.folders.first().cloned();
    // Only offer "Open folder" when the folder is really on this PC.
    let open_folder = folder
        .as_ref()
        .filter(|path| std::path::Path::new(path.as_str()).is_dir())
        .cloned();

    // -- top row: title and buttons ------------------------------------------
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    if let Some(path) = &open_folder {
        let fg = tokens.on_secondary_container();
        buttons.push(
            AnimatedButton::new(
                row![icon(icons::FOLDER, 16.0, move |_| fg), text("Open folder").size(12)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .padding(theme::padding4(8.0, 14.0, 8.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenFolder(path.clone()))
            .style(theme::button_style::tonal(tokens))
            .into(),
        );
    }
    buttons.push(refresh_button(busy, tokens));
    buttons.push(sync_button(can_sync, tokens));
    let title_row = row![
        text("Steam Cloud")
            .size(15)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .width(Length::Fill),
        row(buttons).spacing(6).align_y(Alignment::Center),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let mut head: Vec<Element<'a, Message>> = vec![title_row.into()];
    if let Some(path) = &folder {
        head.push(
            text(format!("Save folder: {path}"))
                .size(11)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }

    // -- phase banner ---------------------------------------------------------
    let phase_banner: Element<'a, Message> = match &snapshot.phase {
        CloudPhase::Loading => muted_banner("Looking at Steam Cloud…"),
        CloudPhase::Syncing => muted_banner("Syncing with Steam Cloud…"),
        CloudPhase::Ready => {
            if !snapshot.note.is_empty() {
                muted_banner(&snapshot.note)
            } else if snapshot.pending() == 0 {
                ok_banner("Everything is already in sync.")
            } else if snapshot.conflicts() > 0 {
                warn_banner(&format!(
                    "{} file(s) changed on both sides. Pick which copy wins, then press Sync now.",
                    snapshot.conflicts()
                ))
            } else {
                muted_banner(&format!("{} file(s) ready to sync.", snapshot.pending()))
            }
        }
        CloudPhase::Done { uploaded, downloaded, deleted } => {
            if *uploaded == 0 && *downloaded == 0 && *deleted == 0 {
                ok_banner("Everything is already in sync.")
            } else {
                ok_banner(&format!(
                    "Synced · {uploaded} uploaded · {downloaded} downloaded · {deleted} removed"
                ))
            }
        }
        CloudPhase::Failed(message) => error_banner(message),
    };

    // -- conflicts ------------------------------------------------------------
    let conflicts: Option<Element<'a, Message>> = if snapshot.conflicts() > 0 {
        let chips: Vec<Element<'a, Message>> = [ConflictChoice::KeepNewest, ConflictChoice::KeepLocal, ConflictChoice::KeepRemote]
            .iter()
            .map(|&choice| {
                let selected = choice == state.choice;
                AnimatedButton::new(text(choice.label()).size(12).font(iced::Font {
                    weight: iced::font::Weight::Medium,
                    ..iced::Font::DEFAULT
                }))
                .padding(theme::padding4(7.0, 12.0, 7.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::ChoiceChanged(choice))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into()
            })
            .collect();
        Some(
            column![
                text("Resolve conflicts")
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("These files changed on this PC and in Steam Cloud. Pick which copy wins when you sync.")
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                container(FlowRow::new(chips, 6.0).line_spacing(6.0).width(Length::Fill))
                    .padding(theme::padding4(8.0, 0.0, 0.0, 0.0)),
            ]
            .spacing(3)
            .width(Length::Fill)
            .into(),
        )
    } else {
        None
    };

    // -- files ----------------------------------------------------------------
    let can_act = snapshot.enabled && !snapshot.folders.is_empty();
    let file_rows: Vec<Element<'a, Message>> = snapshot
        .files
        .iter()
        .map(|file| file_row(file, busy || !can_act, tokens))
        .collect();
    let files_body: Element<'a, Message> = if file_rows.is_empty() {
        text("No save files yet. They appear after the game writes a save.")
            .size(12)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into()
    } else {
        column(file_rows).spacing(8).into()
    };
    let files_card = card(
        column![
            row![
                text("Files")
                    .size(14)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                theme::space(Length::Fill, Length::Shrink),
                text(format!("{} file(s)", snapshot.files.len()))
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .align_y(Alignment::Center)
            .padding(theme::padding4(0.0, 0.0, 8.0, 0.0)),
            files_body,
        ]
        .spacing(0),
    );

    let mut content: Vec<Element<'a, Message>> = vec![
        column(head).spacing(4).width(Length::Fill).into(),
        phase_banner,
    ];
    if let Some(conflicts) = conflicts {
        content.push(conflicts);
    }
    content.push(files_card);
    if snapshot.last_sync_unix > 0 {
        content.push(
            text(format!("Last sync: {}", fmt_unix_utc(snapshot.last_sync_unix)))
                .size(11)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    column(content).spacing(10).width(Length::Fill).into()
}

fn refresh_button<'a>(busy: bool, tokens: Tokens) -> Element<'a, Message> {
    let ink = if busy { theme::OUTLINE } else { tokens.primary() };
    AnimatedButton::new(icon(icons::SYNC, 16.0, move |_| ink))
        .padding(theme::padding4(8.0, 9.0, 8.0, 9.0))
        .clip_radius(theme::PILL)
        .on_press_maybe((!busy).then_some(Message::Refresh))
        .disabled(busy)
        .style(theme::button_style::tonal(tokens))
        .into()
}

fn sync_button<'a>(enabled: bool, tokens: Tokens) -> Element<'a, Message> {
    let ink = if enabled { tokens.on_primary() } else { theme::OUTLINE };
    AnimatedButton::new(
        row![
            icon(icons::CLOUD, 15.0, move |_| ink),
            text("Sync now").size(12).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 12.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(enabled.then_some(Message::SyncNow))
    .disabled(!enabled)
    .style(theme::button_style::filled(tokens))
    .into()
}

/// Small text button in a file tile ("Upload", "Delete cloud", ...).
fn file_action_button<'a>(label: &'static str, danger: bool, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label).size(11).font(iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }))
    .padding(theme::padding4(5.0, 10.0, 5.0, 10.0))
    .clip_radius(theme::PILL)
    .on_press(message)
    .style(move |t, status| {
        if danger {
            theme::button_style::danger(t, status)
        } else {
            theme::button_style::tonal(tokens)(t, status)
        }
    })
    .into()
}

fn file_row<'a>(file: &CloudFile, busy: bool, tokens: Tokens) -> Element<'a, Message> {
    let (role, dot_color) = match &file.state {
        CloudFileState::Synced => (theme::Role::Success, theme::SUCCESS),
        CloudFileState::Upload | CloudFileState::Download => (theme::Role::Accent, tokens.primary()),
        CloudFileState::DeleteRemote | CloudFileState::DeleteLocal => (theme::Role::Warning, theme::WARNING),
        CloudFileState::Conflict | CloudFileState::Failed(_) => (theme::Role::Danger, theme::ERROR),
    };
    let detail = match &file.state {
        CloudFileState::Failed(message) => format!("Failed: {message}"),
        _ => {
            let local = if file.local_modified > 0 {
                format!("Local {} · {}", size_text(file.local_size), fmt_unix_utc(file.local_modified))
            } else {
                format!("Local {}", size_text(file.local_size))
            };
            let cloud = if file.remote_modified > 0 {
                format!("Cloud {} · {}", size_text(file.remote_size), fmt_unix_utc(file.remote_modified))
            } else {
                format!("Cloud {}", size_text(file.remote_size))
            };
            format!("{local} · {cloud}")
        }
    };
    let chip_label = file.state.label();
    let chip_style = theme::chip_style(role, tokens);
    let chip = container(
        row![
            container(theme::space(Length::Fixed(7.0), Length::Fixed(7.0))).style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(dot_color)),
                border: Border { radius: 4.0.into(), ..Border::default() },
                ..container::Style::default()
            }),
            text(chip_label).size(11).style(move |_t: &Theme| iced::widget::text::Style {
                color: Some(dot_color)
            }),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(22.0))
    .padding([0, 8])
    .align_y(Alignment::Center)
    .style(move |t: &Theme| chip_style(t));

    // Per-file actions: sync one file on its own, or delete the cloud copy.
    let mut actions: Vec<Element<'a, Message>> = Vec::new();
    if !busy {
        let raw = file.raw_name.clone();
        match &file.state {
            CloudFileState::Upload => actions.push(file_action_button(
                "Upload",
                false,
                Message::FileAction { raw_name: raw, action: CloudFileAction::Upload },
                tokens,
            )),
            CloudFileState::Download => actions.push(file_action_button(
                "Download",
                false,
                Message::FileAction { raw_name: raw, action: CloudFileAction::Download },
                tokens,
            )),
            CloudFileState::Conflict => {
                actions.push(file_action_button(
                    "Use local",
                    false,
                    Message::FileAction { raw_name: raw.clone(), action: CloudFileAction::Upload },
                    tokens,
                ));
                actions.push(file_action_button(
                    "Use cloud",
                    false,
                    Message::FileAction { raw_name: raw, action: CloudFileAction::Download },
                    tokens,
                ));
            }
            CloudFileState::DeleteRemote => actions.push(file_action_button(
                "Delete cloud",
                true,
                Message::FileAction { raw_name: raw, action: CloudFileAction::DeleteRemote },
                tokens,
            )),
            CloudFileState::Synced if file.remote_size > 0 => actions.push(file_action_button(
                "Delete cloud",
                true,
                Message::FileAction { raw_name: raw, action: CloudFileAction::DeleteRemote },
                tokens,
            )),
            _ => {}
        }
    }

    let mut detail_line: Vec<Element<'a, Message>> = vec![
        text(detail)
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .wrapping(Wrapping::WordOrGlyph)
            .width(Length::Fill)
            .into(),
    ];
    if !actions.is_empty() {
        detail_line.push(row(actions).spacing(4).align_y(Alignment::Center).into());
    }

    container(
        column![
            row![
                text(file.name.clone())
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                    .wrapping(Wrapping::WordOrGlyph)
                    .width(Length::Fill),
                chip,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill),
            row(detail_line).spacing(8).align_y(Alignment::Center).width(Length::Fill),
        ]
        .spacing(4)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(9.0, 11.0, 9.0, 11.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::SURFACE_LOW)),
        text_color: Some(theme::ON_SURFACE),
        border: Border { radius: 12.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn muted_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        text(message.to_string())
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .width(Length::Fill)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(theme::surface::low)
    .into()
}

fn ok_banner<'a>(message: &str) -> Element<'a, Message> {
    let tone = row![
        icon(icons::CHECK, 15.0, |_| theme::SUCCESS),
        text(message.to_string())
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .width(Length::Fill)
            .style(|_t: &Theme| iced::widget::text::Style {
                color: Some(theme::ON_SURFACE)
            }),
    ]
    .spacing(7)
    .align_y(Alignment::Center);
    container(tone)
        .width(Length::Fill)
        .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
        .style(theme::surface::low)
        .into()
}

fn warn_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        row![
            icon(icons::WARNING, 15.0, |_| theme::WARNING),
            text(message.to_string())
                .size(12)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::ON_SURFACE)
                }),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(theme::surface::low)
    .into()
}

fn error_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        row![
            icon(icons::WARNING, 15.0, |_| theme::ERROR),
            text(message.to_string())
                .size(12)
                .wrapping(Wrapping::WordOrGlyph)
                .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ON_ERROR_CONTAINER) })
                .width(Length::Fill),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(theme::surface::error_banner)
    .into()
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(theme::padding4(12.0, 12.0, 10.0, 12.0))
        .style(theme::surface::card)
        .into()
}
