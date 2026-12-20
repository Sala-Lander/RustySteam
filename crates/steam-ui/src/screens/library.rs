//! The main screen: a search + filterable list of owned games on the left,
//! a detail panel on the right with the primary install/play action and
//! (for an in-progress install) a live progress readout.
//!
//! "Install"/"Play" here just flips a [`InstallStatus`] through its mock
//! states on a timer (see [`Message::InstallTick`]) - the seam where the
//! real pipeline plugs in later is exactly these two messages
//! ([`Message::InstallRequested`], [`Message::LaunchRequested`]): swapping
//! their handlers for real `steam_content`/`steam_install`/`steam_launch`
//! calls (as `steam-cli`'s `install_depot_from_cdn`/`maybe_launch_app`
//! already do against the live network) doesn't need to touch the view.

use std::collections::HashMap;

use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Subscription, Task};

use crate::data::mock::{self, INSTALL_TICK};
use crate::data::model::{AppId, Game, InstallStatus, Progress};
use crate::icons::{self, icon};
use crate::theme;
use crate::widgets::game_tile;

#[derive(Debug, Clone)]
pub enum Message {
    SearchChanged(String),
    GameSelected(AppId),
    InstallRequested(AppId),
    UpdateRequested(AppId),
    LaunchRequested(AppId),
    UninstallRequested(AppId),
    InstallTick,
}

pub struct State {
    games: Vec<Game>,
    selected: Option<AppId>,
    search: String,
    paused_progress: HashMap<AppId, Progress>,
}

impl Default for State {
    fn default() -> Self {
        let games = mock::initial_games();
        let selected = games.first().map(|g| g.app_id);
        Self {
            games,
            selected,
            search: String::new(),
            paused_progress: HashMap::new(),
        }
    }
}

impl State {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SearchChanged(v) => {
                self.search = v;
                Task::none()
            }
            Message::GameSelected(id) => {
                self.selected = Some(id);
                Task::none()
            }
            Message::InstallRequested(id) | Message::UpdateRequested(id) => {
                if let Some(game) = self.game_mut(id) {
                    // A plausible fixed size for the mock - a real
                    // implementation reads this from the manifest's
                    // `ContentManifestMetadata::cb_disk_original`, exactly
                    // as `steam_install`'s ACF writer already does.
                    game.status = InstallStatus::Installing {
                        progress: mock::fresh_progress(2_400_000_000),
                    };
                }
                Task::none()
            }
            Message::LaunchRequested(id) => {
                if let Some(game) = self.game_mut(id) {
                    game.status = InstallStatus::Launching;
                }
                Task::none()
            }
            Message::UninstallRequested(id) => {
                if let Some(game) = self.game_mut(id) {
                    game.status = InstallStatus::NotInstalled;
                }
                Task::none()
            }
            Message::InstallTick => {
                for game in &mut self.games {
                    if let InstallStatus::Installing { progress } = &mut game.status {
                        let mut p = progress.clone();
                        let done = mock::advance_install(&mut p);
                        game.status = if done {
                            InstallStatus::Installed {
                                install_dir: std::path::PathBuf::from(format!(
                                    "C:/RustySteam/steamapps/common/{}",
                                    game.name
                                )),
                                size_on_disk_bytes: p.bytes_total,
                            }
                        } else {
                            InstallStatus::Installing { progress: p }
                        };
                    } else if matches!(game.status, InstallStatus::Launching) {
                        game.status = InstallStatus::Running;
                    }
                }
                Task::none()
            }
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let any_installing = self
            .games
            .iter()
            .any(|g| matches!(g.status, InstallStatus::Installing { .. } | InstallStatus::Launching));
        if any_installing {
            iced::time::every(INSTALL_TICK).map(|_| Message::InstallTick)
        } else {
            Subscription::none()
        }
    }

    fn game_mut(&mut self, id: AppId) -> Option<&mut Game> {
        self.games.iter_mut().find(|g| g.app_id == id)
    }

    fn game(&self, id: AppId) -> Option<&Game> {
        self.games.iter().find(|g| g.app_id == id)
    }

    /// Everything the downloads screen reads - it's a view over this
    /// state's games, not a separate list, so pausing/cancelling here and
    /// progress ticking on the library screen can never disagree.
    pub fn games(&self) -> &[Game] {
        &self.games
    }

    /// `Installing` <-> `Queued` (the "pause"/"resume" button on the
    /// downloads screen) - a queued item is simply skipped by
    /// [`Message::InstallTick`]'s loop above, so this alone is enough to
    /// stop or resume its progress.
    pub fn toggle_pause(&mut self, id: AppId) {
        // Borrows `self.games` directly (rather than through the
        // `game_mut` helper, which takes `&mut self` and so would keep the
        // *whole* struct borrowed) so this can still reach
        // `self.paused_progress` below while `game` is alive.
        let Some(game) = self.games.iter_mut().find(|g| g.app_id == id) else {
            return;
        };
        match &game.status {
            InstallStatus::Installing { progress } => {
                let progress = progress.clone();
                game.status = InstallStatus::Queued;
                // Remember where it was paused so resuming continues from
                // here instead of restarting from zero.
                self.paused_progress.insert(id, progress);
            }
            InstallStatus::Queued => {
                let progress = self
                    .paused_progress
                    .remove(&id)
                    .unwrap_or_else(|| mock::fresh_progress(2_400_000_000));
                game.status = InstallStatus::Installing { progress };
            }
            _ => {}
        }
    }

    pub fn cancel(&mut self, id: AppId) {
        self.paused_progress.remove(&id);
        if let Some(game) = self.game_mut(id) {
            if matches!(
                game.status,
                InstallStatus::Installing { .. } | InstallStatus::Queued
            ) {
                game.status = InstallStatus::NotInstalled;
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        row![self.sidebar(), self.detail_panel()]
            .height(Length::Fill)
            .into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let needle = self.search.to_ascii_lowercase();
        let rows: Vec<Element<'_, Message>> = self
            .games
            .iter()
            .filter(|g| needle.is_empty() || g.name.to_ascii_lowercase().contains(&needle))
            .map(|g| {
                game_tile::library_row(g, self.selected == Some(g.app_id), Message::GameSelected(g.app_id))
            })
            .collect();

        // The search icon sits inside the field itself via `text_input`'s
        // own `icon()` slot (a real SVG glyph swapped in for the blank
        // placeholder character that slot otherwise requires isn't wired
        // up yet - see the icon crate's doc comment - so a small
        // `icons::SEARCH` is drawn just to its left instead).
        let search_bar = text_input("Zoeken in bibliotheek", &self.search)
            .on_input(Message::SearchChanged)
            .padding(10)
            .style(theme::input_style::normal);

        let header = row![icon(icons::SEARCH, 15.0, theme::color::muted), search_bar]
            .spacing(8)
            .align_y(Alignment::Center);

        let list = scrollable(column(rows).spacing(4).padding([0, 4])).height(Length::Fill);

        container(
            column![
                container(
                    row![
                        text("Bibliotheek").size(16),
                        theme::space(Length::Fill, Length::Shrink),
                        text(format!("{}", self.games.len())).size(12).style(|t: &iced::Theme| {
                            iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                        }),
                    ]
                    .align_y(Alignment::Center)
                )
                .padding(theme::padding4(16.0, 16.0, 8.0, 16.0)),
                container(header).padding(theme::padding4(0.0, 16.0, 12.0, 16.0)),
                list,
            ]
            .spacing(0),
        )
        .width(Length::Fixed(320.0))
        .height(Length::Fill)
        .style(theme::surface::raised)
        .into()
    }

    fn detail_panel(&self) -> Element<'_, Message> {
        let Some(game) = self.selected.and_then(|id| self.game(id)) else {
            return container(
                text("Selecteer een spel in je bibliotheek")
                    .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into();
        };

        let header = row![
            game_tile::cover(game, 96.0),
            column![
                text(game.name.clone()).size(26),
                text(game.kind.clone()).size(13).style(|t: &iced::Theme| {
                    iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                }),
                game_tile::status_chip(&game.status),
            ]
            .spacing(6),
        ]
        .spacing(20)
        .align_y(Alignment::Start);

        let mut actions = row![].spacing(10);
        let id = game.app_id;
        actions = match &game.status {
            InstallStatus::NotInstalled => actions.push(
                button(row![icon(icons::DOWNLOADS, 16.0, |_| iced::Color::WHITE), text("Installeren")].spacing(8).align_y(Alignment::Center))
                    .padding([10, 20])
                    .on_press(Message::InstallRequested(id))
                    .style(theme::button_style::filled),
            ),
            InstallStatus::Installed { .. } => actions
                .push(
                    button(row![icon(icons::PLAY, 16.0, |_| iced::Color::WHITE), text("Spelen")].spacing(8).align_y(Alignment::Center))
                        .padding([10, 24])
                        .on_press(Message::LaunchRequested(id))
                        .style(theme::button_style::filled),
                )
                .push(
                    button(text("Verwijderen"))
                        .padding([10, 16])
                        .on_press(Message::UninstallRequested(id))
                        .style(theme::button_style::danger),
                ),
            InstallStatus::UpdateAvailable { .. } => actions.push(
                button(row![icon(icons::DOWNLOADS, 16.0, |_| iced::Color::WHITE), text("Bijwerken")].spacing(8).align_y(Alignment::Center))
                    .padding([10, 20])
                    .on_press(Message::UpdateRequested(id))
                    .style(theme::button_style::filled),
            ),
            InstallStatus::Running => {
                actions.push(button(text("Actief")).padding([10, 20]).style(theme::button_style::tonal))
            }
            InstallStatus::Queued | InstallStatus::Installing { .. } | InstallStatus::Launching => {
                actions.push(button(text("Bezig...")).padding([10, 20]).style(theme::button_style::tonal))
            }
            InstallStatus::Failed { .. } => actions.push(
                button(text("Opnieuw proberen"))
                    .padding([10, 20])
                    .on_press(Message::InstallRequested(id))
                    .style(theme::button_style::filled),
            ),
        };

        let mut body = column![header, actions].spacing(20);

        if let InstallStatus::Installing { progress } = &game.status {
            body = body.push(game_tile::install_progress(progress));
        }
        if let InstallStatus::Failed { message } = &game.status {
            body = body.push(
                row![
                    icon(icons::WARNING, 14.0, theme::color::danger),
                    text(message.clone()).size(12).style(|t: &iced::Theme| {
                        iced::widget::text::Style { color: Some(theme::color::danger(t)) }
                    }),
                ]
                .spacing(6),
            );
        }

        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(32)
            .style(theme::surface::base)
            .into()
    }
}
