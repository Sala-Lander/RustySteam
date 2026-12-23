//! Cloud saves screen: pick an installed game on the left, see what Steam
//! Cloud holds for it on the right, resolve conflicts and sync.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, row, scrollable, text};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use crate::data::model::{
    fmt_disk_bytes, AppId, CloudFile, CloudFileState, CloudPhase, CloudSnapshot, ConflictChoice, Game, InstallStatus,
};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

#[derive(Debug, Clone)]
pub enum Message {
    /// A game was clicked in the list.
    GameSelected(AppId),
    /// Look again at the selected game (refresh).
    Refresh,
    /// Sync the selected game with the chosen conflict rule.
    SyncNow,
    /// Pick which copy wins when a file changed on both sides.
    ChoiceChanged(ConflictChoice),
}

/// State of the Cloud saves screen while the app runs.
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

fn is_installed(game: &Game) -> bool {
    matches!(game.status, InstallStatus::Installed { .. })
}

pub fn view<'a>(state: &State, games: &[Game], tokens: Tokens) -> Element<'a, Message> {
    let list = game_list(state, games, tokens);
    let detail = detail_pane(state, tokens);
    row![list, detail].width(Length::Fill).height(Length::Fill).into()
}

fn game_list<'a>(state: &State, games: &[Game], tokens: Tokens) -> Element<'a, Message> {
    let installed: Vec<&Game> = games.iter().filter(|game| is_installed(game)).collect();
    let head = container(
        column![
            text("Cloud saves")
                .size(22)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text("Steam Cloud saves of your installed games")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(2),
    )
    .width(Length::Fill)
    .padding(theme::padding4(20.0, 18.0, 12.0, 18.0));

    let head_divider = container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider);

    let body: Element<'a, Message> = if installed.is_empty() {
        container(
            column![
                text("No installed games yet")
                    .size(14)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Cloud saves need the game's save folder on this PC.")
                    .size(12)
                    .align_x(Alignment::Center)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center(Length::Fill)
        .into()
    } else {
        let rows: Vec<Element<'a, Message>> = installed
            .iter()
            .map(|game| {
                let picked = state.selected == Some(game.app_id);
                let pending = state
                    .snapshot
                    .as_ref()
                    .filter(|snapshot| snapshot.app_id == game.app_id)
                    .map(|snapshot| snapshot.pending())
                    .unwrap_or(0);
                let icon_color = if picked { tokens.primary() } else { theme::ON_SURFACE_VARIANT };
                let mut line: Vec<Element<'a, Message>> = vec![
                    icon(icons::CLOUD, 18.0, move |_| icon_color).into(),
                    column![
                        text(game.name.clone())
                            .size(13)
                            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                            .wrapping(Wrapping::WordOrGlyph)
                            .width(Length::Fill),
                        text("Installed")
                            .size(11)
                            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                    ]
                    .spacing(1)
                    .width(Length::Fill)
                    .into(),
                ];
                if pending > 0 {
                    let fg = tokens.on_primary();
                    line.push(
                        container(
                            text(pending.to_string())
                                .size(11)
                                .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
                                .style(move |_t: &Theme| iced::widget::text::Style { color: Some(fg) }),
                        )
                        .padding([1, 7])
                        .style(move |_t: &Theme| container::Style {
                            background: Some(Background::Color(tokens.primary())),
                            border: Border { radius: theme::PILL.into(), ..Border::default() },
                            ..container::Style::default()
                        })
                        .into(),
                    );
                }
                AnimatedButton::new(row(line).spacing(10).align_y(Alignment::Center).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(9.0, 10.0, 9.0, 10.0))
                    .clip_radius(14.0)
                    .on_press(Message::GameSelected(game.app_id))
                    .style(theme::button_style::plain_row(picked))
                    .into()
            })
            .collect();
        let list = scrollable(container(column(rows).spacing(2).width(Length::Fill)).padding(theme::padding4(6.0, 10.0, 12.0, 10.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrollable_style);
        container(list).width(Length::Fill).height(Length::Fill).into()
    };

    container(column![head, head_divider, body].height(Length::Fill).width(Length::Fill))
        .width(Length::Fixed(296.0))
        .height(Length::Fill)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_LOW)),
            border: Border {
                color: theme::OUTLINE_VARIANT,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn detail_pane<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let Some(snapshot) = state.current() else {
        let (title, sub) = match state.selected {
            Some(_) => ("Looking at Steam Cloud…", "Reading the cloud config and save files."),
            None => ("Pick an installed game", "Its Steam Cloud saves show up here."),
        };
        return container(
            column![
                icon(icons::CLOUD, 42.0, |_| theme::OUTLINE),
                text(title)
                    .size(16)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text(sub)
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center(Length::Fill)
        .into();
    };

    let busy = snapshot.phase.is_busy();
    let can_sync = snapshot.enabled && !busy && snapshot.pending() > 0;

    // -- header ---------------------------------------------------------------
    let folders = if snapshot.folders.is_empty() {
        String::new()
    } else {
        format!("Save folder: {}", snapshot.folders.join(", "))
    };
    // Material layout: one centred content column with a readable maximum
    // width; the header uses the same column so the title, buttons and cards
    // line up. 24 px side margins, 16 px card padding, 8 px grid.
    const CONTENT_W: f32 = 640.0;
    // Title and buttons share one row; the save folder gets its own full-width
    // line below it, so a long path can never run under the buttons.
    let title_row = row![
        text(snapshot.app_name.clone())
            .size(20)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .wrapping(Wrapping::WordOrGlyph)
            .width(Length::Fill),
        refresh_button(busy, tokens),
        sync_button(can_sync, tokens),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let mut head_parts: Vec<Element<'a, Message>> = vec![title_row.into()];
    if !folders.is_empty() {
        head_parts.push(
            text(folders)
                .size(12)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    let head = container(
        container(column(head_parts).spacing(6).width(Length::Fill))
            .width(Length::Fill)
            .max_width(CONTENT_W),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .padding(theme::padding4(20.0, 24.0, 12.0, 24.0));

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
    let conflicts = if snapshot.conflicts() > 0 {
        let chips: Vec<Element<'a, Message>> = [ConflictChoice::KeepNewest, ConflictChoice::KeepLocal, ConflictChoice::KeepRemote]
            .iter()
            .map(|&choice| {
                let selected = choice == state.choice;
                AnimatedButton::new(text(choice.label()).size(13).font(iced::Font {
                    weight: iced::font::Weight::Medium,
                    ..iced::Font::DEFAULT
                }))
                .padding(theme::padding4(9.0, 16.0, 9.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press(Message::ChoiceChanged(choice))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into()
            })
            .collect();
        card(
            column![
                card_title("Resolve conflicts"),
                text("These files changed on this PC and in Steam Cloud. Pick which copy wins when you sync.")
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                container(FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill))
                    .padding(theme::padding4(12.0, 0.0, 0.0, 0.0)),
            ]
            .spacing(4),
        )
    } else {
        theme::space(Length::Fill, Length::Shrink).into()
    };

    // -- files ----------------------------------------------------------------
    let file_rows: Vec<Element<'a, Message>> = snapshot.files.iter().map(|file| file_row(file, tokens)).collect();
    let files_body: Element<'a, Message> = if file_rows.is_empty() {
        text("No save files yet. They appear after the game writes a save.")
            .size(13)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into()
    } else {
        // Clear gaps between the file tiles so their rounded edges never
        // touch or look stacked on top of each other.
        column(file_rows).spacing(8).into()
    };
    let files_card = card(
        column![
            row![
                text("Files")
                    .size(16)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                theme::space(Length::Fill, Length::Shrink),
                text(format!("{} file(s)", snapshot.files.len()))
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .align_y(Alignment::Center)
            .padding(theme::padding4(0.0, 0.0, 10.0, 0.0)),
            files_body,
        ]
        .spacing(0),
    );

    let last_sync: Element<'a, Message> = if snapshot.last_sync_unix > 0 {
        text(format!("Last sync: {}", fmt_unix_utc(snapshot.last_sync_unix)))
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into()
    } else {
        theme::space(Length::Shrink, Length::Shrink).into()
    };

    let content = column![phase_banner, conflicts, files_card, last_sync]
        .spacing(12)
        .width(Length::Fill)
        .max_width(CONTENT_W);
    let scroll = scrollable(
        container(content)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding(theme::padding4(8.0, 24.0, 24.0, 24.0)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    column![head, scroll].width(Length::Fill).height(Length::Fill).into()
}

fn refresh_button<'a>(busy: bool, tokens: Tokens) -> Element<'a, Message> {
    let ink = if busy { theme::OUTLINE } else { tokens.primary() };
    AnimatedButton::new(icon(icons::SYNC, 18.0, move |_| ink))
        .padding(theme::padding4(9.0, 11.0, 9.0, 11.0))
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
            icon(icons::CLOUD, 16.0, move |_| ink),
            text("Sync now").size(13).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(10.0, 18.0, 10.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(enabled.then_some(Message::SyncNow))
    .disabled(!enabled)
    .style(theme::button_style::filled(tokens))
    .into()
}

fn file_row<'a>(file: &CloudFile, tokens: Tokens) -> Element<'a, Message> {
    let (role, dot_color) = match &file.state {
        CloudFileState::Synced => (theme::Role::Success, theme::SUCCESS),
        CloudFileState::Upload | CloudFileState::Download => (theme::Role::Accent, tokens.primary()),
        CloudFileState::DeleteRemote | CloudFileState::DeleteLocal => (theme::Role::Warning, theme::WARNING),
        CloudFileState::Conflict | CloudFileState::Failed(_) => (theme::Role::Danger, theme::ERROR),
    };
    let detail = match &file.state {
        CloudFileState::Failed(message) => format!("Failed: {message}"),
        _ => format!(
            "Local {} · Cloud {}",
            size_text(file.local_size),
            size_text(file.remote_size)
        ),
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
            text(chip_label).size(12).style(move |_t: &Theme| iced::widget::text::Style {
                color: Some(dot_color)
            }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(24.0))
    .padding([0, 9])
    .align_y(Alignment::Center)
    .style(move |t: &Theme| chip_style(t));

    container(
        row![
            column![
                text(file.name.clone())
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                    .wrapping(Wrapping::WordOrGlyph)
                    .width(Length::Fill),
                text(detail)
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .wrapping(Wrapping::WordOrGlyph)
                    .width(Length::Fill),
            ]
            .spacing(2)
            .width(Length::Fill),
            chip,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    // Flat inset tile: no outline, so tiles cannot stack their borders.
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
            .size(13)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
    .style(theme::surface::low)
    .into()
}

fn ok_banner<'a>(message: &str) -> Element<'a, Message> {
    let tone = container(
        row![
            icon(icons::CHECK, 16.0, |_| theme::SUCCESS),
            text(message.to_string()).size(13).style(|_t: &Theme| iced::widget::text::Style {
                color: Some(theme::ON_SURFACE)
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    container(tone)
        .width(Length::Fill)
        .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
        .style(theme::surface::low)
        .into()
}

fn warn_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        row![
            icon(icons::WARNING, 16.0, |_| theme::WARNING),
            text(message.to_string()).size(13).style(|_t: &Theme| iced::widget::text::Style {
                color: Some(theme::ON_SURFACE)
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
    .style(theme::surface::low)
    .into()
}

fn error_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        row![
            icon(icons::WARNING, 16.0, |_| theme::ERROR),
            text(message.to_string())
                .size(13)
                .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ON_ERROR_CONTAINER) })
                .width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
    .style(theme::surface::error_banner)
    .into()
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(theme::padding4(16.0, 16.0, 12.0, 16.0))
        .style(theme::surface::card)
        .into()
}

fn card_title<'a>(label: &'static str) -> Element<'a, Message> {
    container(
        text(label)
            .size(16)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
    )
    .padding(theme::padding4(0.0, 0.0, 6.0, 0.0))
    .into()
}
