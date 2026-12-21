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

use iced::widget::{button, column, container, row, scrollable, stack, text, text_input};
use iced::{Alignment, Element, Length, Subscription, Task};

use crate::data::mock::{self, INSTALL_TICK};
use crate::data::model::{AppId, Game, InstallStatus, Progress};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::game_tile;

#[derive(Debug, Clone)]
pub enum Message {
    SearchChanged(String),
    FilterChanged(Filter),
    GameSelected(AppId),
    InstallRequested(AppId),
    UpdateRequested(AppId),
    LaunchRequested(AppId),
    UninstallRequested(AppId),
    InstallTick,
    /// Fires every redrawn frame (via `iced::window::frames()`, see
    /// `App::subscription`) while an install/launch is in progress -
    /// doesn't touch any game's state, it only exists so `view()` gets
    /// invoked again often enough for the wave-progress canvas to read a
    /// freshly-advanced `theme::elapsed()` between actual `InstallTick`s.
    FrameTick,
    /// The detail panel's "Eigenschappen" button - a properties dialog
    /// isn't built yet (this phase has no modal/dialog system at all),
    /// so for now this is a kept-ready no-op rather than a dead button.
    PropertiesRequested(AppId),
}

/// The library sidebar's filter chips - matches the design reference's
/// "Alles / Geïnstalleerd / Downloaden / Niet geïnstalleerd" row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Installed,
    Downloading,
    NotInstalled,
}

impl Filter {
    const ALL: [Filter; 4] = [Filter::All, Filter::Installed, Filter::Downloading, Filter::NotInstalled];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "Alles",
            Filter::Installed => "Geïnstalleerd",
            Filter::Downloading => "Downloaden",
            Filter::NotInstalled => "Niet geïnstalleerd",
        }
    }

    fn matches(self, status: &InstallStatus) -> bool {
        match self {
            Filter::All => true,
            Filter::Installed => status.is_installed_or_better(),
            Filter::Downloading => matches!(status, InstallStatus::Installing { .. } | InstallStatus::Queued),
            Filter::NotInstalled => matches!(status, InstallStatus::NotInstalled),
        }
    }
}

pub struct State {
    games: Vec<Game>,
    selected: Option<AppId>,
    search: String,
    filter: Filter,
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
            filter: Filter::All,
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
            Message::FilterChanged(f) => {
                self.filter = f;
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
            Message::FrameTick => Task::none(),
            Message::PropertiesRequested(_) => Task::none(),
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

    /// The *other* subscription installs/launches need: a redraw every
    /// frame so the wave-progress canvas keeps animating between ticks.
    /// Kept separate from [`subscription`] (which drives the actual
    /// progress) so `app.rs` can combine it with the downloads screen's
    /// own need for the same thing without double-ticking game state.
    pub fn wants_frame_ticks(&self) -> bool {
        self.games
            .iter()
            .any(|g| matches!(g.status, InstallStatus::Installing { .. } | InstallStatus::Launching))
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

    pub fn paused_progress(&self) -> &HashMap<AppId, Progress> {
        &self.paused_progress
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

    /// The downloads screen's header "Alles pauzeren"/"Alles hervatten"
    /// toggle: pause every `Installing` item if any is active, otherwise
    /// resume every `Queued` one - mirrors [`toggle_pause`](Self::toggle_pause)
    /// per item rather than duplicating its logic.
    pub fn toggle_pause_all(&mut self) {
        let any_installing = self.games.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. }));
        let ids: Vec<AppId> = self
            .games
            .iter()
            .filter(|g| {
                if any_installing {
                    matches!(g.status, InstallStatus::Installing { .. })
                } else {
                    matches!(g.status, InstallStatus::Queued)
                }
            })
            .map(|g| g.app_id)
            .collect();
        for id in ids {
            self.toggle_pause(id);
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

    pub fn view(&self, tokens: Tokens) -> Element<'_, Message> {
        row![self.sidebar(tokens), self.detail_panel(tokens)].height(Length::Fill).into()
    }

    fn sidebar(&self, tokens: Tokens) -> Element<'_, Message> {
        let needle = self.search.to_ascii_lowercase();
        let rows: Vec<Element<'_, Message>> = self
            .games
            .iter()
            .filter(|g| self.filter.matches(&g.status))
            .filter(|g| needle.is_empty() || g.name.to_ascii_lowercase().contains(&needle))
            .map(|g| game_tile::library_row(g, self.selected == Some(g.app_id), tokens, Message::GameSelected(g.app_id)))
            .collect();

        let search_bar = text_input("Zoeken in bibliotheek", &self.search)
            .on_input(Message::SearchChanged)
            .padding(10)
            .style(theme::input_style::normal(tokens));

        let header_row = row![icon(icons::SEARCH, 15.0, theme::color::muted), search_bar].spacing(8).align_y(Alignment::Center);

        let chips = row(Filter::ALL.map(|f| {
            button(text(f.label()).size(12))
                .padding([6, 12])
                .on_press(Message::FilterChanged(f))
                .style(theme::button_style::filter_chip(f == self.filter, tokens))
                .into()
        }))
        .spacing(6);

        let list: Element<'_, Message> = if rows.is_empty() {
            container(
                text("Geen resultaten").size(13).style(|t: &iced::Theme| iced::widget::text::Style {
                    color: Some(theme::color::muted(t)),
                }),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
        } else {
            scrollable(column(rows).spacing(2).padding([0, 6])).height(Length::Fill).into()
        };

        container(
            column![
                container(
                    row![
                        text("Bibliotheek").size(17).font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::DEFAULT
                        }),
                        theme::space(Length::Fill, Length::Shrink),
                        text(format!("{}", self.games.len())).size(12).style(|t: &iced::Theme| {
                            iced::widget::text::Style { color: Some(theme::color::muted(t)) }
                        }),
                    ]
                    .align_y(Alignment::Center)
                )
                .padding(theme::padding4(18.0, 18.0, 12.0, 18.0)),
                container(header_row).padding(theme::padding4(0.0, 18.0, 12.0, 18.0)),
                container(chips).padding(theme::padding4(0.0, 18.0, 14.0, 18.0)),
                list,
            ]
            .spacing(0),
        )
        .width(Length::Fixed(356.0))
        .height(Length::Fill)
        .style(theme::surface::low)
        .into()
    }

    fn detail_panel(&self, tokens: Tokens) -> Element<'_, Message> {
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

        let overlay_text = column![
            text(game.name.clone()).size(30).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
            row![text(game.kind.clone()).size(13), game_tile::status_chip(&game.status, tokens)].spacing(10).align_y(Alignment::Center),
        ]
        .spacing(8);

        let hero = stack![
            game_tile::hero::<Message>(game),
            container(theme::space(Length::Fill, Length::Fill)).style(hero_scrim).height(Length::Fixed(252.0)),
            container(overlay_text).padding(20).width(Length::Fill).height(Length::Fixed(252.0)).align_y(Alignment::End),
        ];

        let mut actions = row![].spacing(10);
        let id = game.app_id;
        actions = match &game.status {
            InstallStatus::NotInstalled => actions.push(
                button(row![icon(icons::DOWNLOADS, 16.0, move |_| tokens.on_primary()), text("Installeren")].spacing(8).align_y(Alignment::Center))
                    .padding([12, 22])
                    .on_press(Message::InstallRequested(id))
                    .style(theme::button_style::filled(tokens)),
            ),
            InstallStatus::Installed { .. } => actions
                .push(
                    button(row![icon(icons::PLAY, 16.0, move |_| tokens.on_primary()), text("Spelen")].spacing(8).align_y(Alignment::Center))
                        .padding([12, 26])
                        .on_press(Message::LaunchRequested(id))
                        .style(theme::button_style::filled(tokens)),
                )
                .push(
                    button(text("Verwijderen"))
                        .padding([12, 18])
                        .on_press(Message::UninstallRequested(id))
                        .style(theme::button_style::danger),
                ),
            InstallStatus::UpdateAvailable { .. } => actions.push(
                button(row![icon(icons::DOWNLOADS, 16.0, move |_| tokens.on_primary()), text("Bijwerken")].spacing(8).align_y(Alignment::Center))
                    .padding([12, 22])
                    .on_press(Message::UpdateRequested(id))
                    .style(theme::button_style::filled(tokens)),
            ),
            InstallStatus::Running => {
                actions.push(button(text("Actief")).padding([12, 22]).style(theme::button_style::tonal(tokens)))
            }
            InstallStatus::Queued | InstallStatus::Installing { .. } | InstallStatus::Launching => {
                actions.push(button(text("Bezig...")).padding([12, 22]).style(theme::button_style::tonal(tokens)))
            }
            InstallStatus::Failed { .. } => actions.push(
                button(text("Opnieuw proberen"))
                    .padding([12, 22])
                    .on_press(Message::InstallRequested(id))
                    .style(theme::button_style::filled(tokens)),
            ),
        };
        // The reference always shows a secondary "Eigenschappen" button
        // next to whichever primary action is current - there's no
        // properties dialog built yet, so this is wired to a no-op
        // message rather than left off entirely.
        actions = actions.push(
            button(row![icon(icons::INFO, 16.0, move |_t| tokens.primary()), text("Eigenschappen")].spacing(8).align_y(Alignment::Center))
                .padding([12, 22])
                .on_press(Message::PropertiesRequested(id))
                .style(theme::button_style::outlined(tokens)),
        );

        let mut body = column![hero, actions].spacing(22);

        if let InstallStatus::Installing { progress } = &game.status {
            body = body.push(
                container(game_tile::install_progress(progress, false, tokens))
                    .padding(16)
                    .width(Length::Fill)
                    .style(theme::surface::card),
            );
        }
        if let InstallStatus::Queued = &game.status {
            if let Some(progress) = self.paused_progress.get(&id) {
                body = body.push(
                    container(game_tile::install_progress(progress, true, tokens))
                        .padding(16)
                        .width(Length::Fill)
                        .style(theme::surface::card),
                );
            }
        }
        body = body.push(
            text(game.description.clone())
                .size(13)
                .style(|t: &iced::Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        );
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

        container(scrollable(body.padding(28)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::surface::base)
            .into()
    }
}

fn hero_scrim(_theme: &iced::Theme) -> iced::widget::container::Style {
    use iced::gradient::Linear;
    use iced::{Background, Gradient, Radians};
    iced::widget::container::Style {
        background: Some(Background::Gradient(Gradient::Linear(
            Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.0, iced::Color { a: 0.0, ..theme::SURFACE })
                .add_stop(1.0, iced::Color { a: 0.92, ..theme::SURFACE }),
        ))),
        ..iced::widget::container::Style::default()
    }
}
