//! Library screen: filterable list on the left, rich detail panel on the
//! right. The games themselves live in `steam-backend`; this screen keeps
//! only what the view needs (search text, filter, selection, the detail
//! fade clock) and shows the latest snapshot the backend sent. The
//! Downloads screen and the detail panel read from this same state.

use std::time::Instant;

use iced::widget::{column, container, image, row, scrollable, stack, text, text_input};
use iced::{Alignment, ContentFit, Element, Length, Theme};

use crate::data::art;
use crate::data::model::{AppId, CompletedItem, Game, InstallStatus, LibrarySnapshot};
use crate::icons::{self, icon};
use crate::motion::{self, Curve, DETAIL_FADE};
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::game_tile::{install_progress, library_row, status_chip_hero};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::motion::{Pop, Zoom};
use crate::widgets::spinner::Spinner;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Installed,
    Downloading,
    NotInstalled,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Installed, Filter::Downloading, Filter::NotInstalled];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Installed => "Installed",
            Filter::Downloading => "Downloading",
            Filter::NotInstalled => "Not installed",
        }
    }

    fn matches(self, game: &Game) -> bool {
        match self {
            Filter::All => true,
            Filter::Installed => game.status.is_installed_or_better(),
            Filter::Downloading => matches!(
                game.status,
                InstallStatus::Installing { .. } | InstallStatus::Paused { .. } | InstallStatus::Queued
            ),
            Filter::NotInstalled => matches!(game.status, InstallStatus::NotInstalled),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SearchChanged(String),
    SearchCleared,
    ResetFilters,
    FilterChanged(Filter),
    GameSelected(AppId),
    PrimaryAction(AppId),
    PauseToggled(AppId),
    CancelRequested(AppId),
    PropertiesRequested(AppId),
}

/// Sentinel for "no detail state seen yet": the library starts empty until
/// the backend sends its first snapshot.
const NO_KIND: u8 = u8::MAX;

pub struct State {
    games: Vec<Game>,
    selected: AppId,
    search: String,
    filter: Filter,
    completed: Vec<CompletedItem>,
    install_dir: String,
    disk_free_bytes: u64,
    disk_total_bytes: u64,
    disk_used_bytes: u64,
    disk_label: String,
    /// Wave clock frozen while a download is paused.
    frozen_secs: f32,
    /// When the right-hand detail pane last changed game or state; drives
    /// its fade-in.
    detail_started: Instant,
    last_detail_kind: u8,
    /// Cached image handles for the cover/hero files the backend downloaded.
    art: art::ArtCache,
}

impl State {
    pub fn new() -> Self {
        Self {
            games: Vec::new(),
            selected: AppId(0),
            search: String::new(),
            filter: Filter::All,
            completed: Vec::new(),
            install_dir: String::new(),
            disk_free_bytes: 0,
            disk_total_bytes: 0,
            disk_used_bytes: 0,
            disk_label: String::new(),
            frozen_secs: 0.0,
            detail_started: Instant::now(),
            last_detail_kind: NO_KIND,
            art: art::ArtCache::new(),
        }
    }

    pub fn art(&self) -> &art::ArtCache {
        &self.art
    }

    pub fn game(&self, id: AppId) -> Option<&Game> {
        self.games.iter().find(|g| g.app_id == id)
    }

    pub fn completed(&self) -> &[CompletedItem] {
        &self.completed
    }

    pub fn disk_free_bytes(&self) -> u64 {
        self.disk_free_bytes
    }

    pub fn disk_total_bytes(&self) -> u64 {
        self.disk_total_bytes
    }

    pub fn disk_used_bytes(&self) -> u64 {
        self.disk_used_bytes
    }

    pub fn disk_label(&self) -> &str {
        &self.disk_label
    }

    pub fn selected(&self) -> Option<&Game> {
        self.game(self.selected)
    }

    /// Take the library exactly as the backend just sent it: games,
    /// completed downloads and the install folder. Picks the first game
    /// when the current selection is gone (the very first snapshot), freezes
    /// the wave clock when a download becomes paused, and restarts the
    /// detail fade when the selected game moves to another state.
    pub fn apply_snapshot(&mut self, snapshot: LibrarySnapshot) {
        let now = Instant::now();
        let was_paused = self.paused_any();
        self.games = snapshot.games;
        self.completed = snapshot.completed;
        self.install_dir = snapshot.install_dir;
        self.disk_free_bytes = snapshot.disk_free_bytes;
        self.disk_total_bytes = snapshot.disk_total_bytes;
        self.disk_used_bytes = snapshot.disk_used_bytes;
        self.disk_label = snapshot.disk_label;
        if self.game(self.selected).is_none() {
            if let Some(first) = self.games.first() {
                self.selected = first.app_id;
                self.last_detail_kind = status_kind(&first.status);
                self.detail_started = now;
            }
        }
        if !was_paused && self.paused_any() {
            self.frozen_secs = theme::now_secs();
        }
        self.sync_detail_kind(now);
    }

    /// True while something on this screen moves on its own: a download is
    /// running, a launch is starting, or the detail pane is fading in.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.games.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. } | InstallStatus::Launching))
            || now.saturating_duration_since(self.detail_started) < DETAIL_FADE
    }

    pub fn paused_any(&self) -> bool {
        self.games.iter().any(|g| matches!(g.status, InstallStatus::Paused { .. }))
    }

    /// The game currently downloading (running or paused), if any.
    pub fn active_download(&self) -> Option<&Game> {
        self.games.iter().find(|g| g.status.is_downloading())
    }

    pub fn queued(&self) -> Vec<&Game> {
        self.games.iter().filter(|g| g.status == InstallStatus::Queued).collect()
    }

    pub fn playing(&self) -> Option<&Game> {
        self.games.iter().find(|g| g.is_playing())
    }

    pub fn downloading_count(&self) -> usize {
        self.games
            .iter()
            .filter(|g| {
                matches!(
                    g.status,
                    InstallStatus::Installing { .. } | InstallStatus::Paused { .. } | InstallStatus::Queued
                )
            })
            .count()
    }

    pub fn frozen_time(&self) -> f32 {
        self.frozen_secs
    }

    pub fn is_launching(&self, id: AppId) -> bool {
        self.game(id).map(|g| g.status == InstallStatus::Launching).unwrap_or(false)
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::SearchChanged(value) => self.search = value,
            Message::SearchCleared => self.search.clear(),
            Message::ResetFilters => {
                self.search.clear();
                self.filter = Filter::All;
            }
            Message::FilterChanged(filter) => self.filter = filter,
            Message::GameSelected(id) => {
                if id != self.selected {
                    if let Some(kind) = self.game(id).map(|g| status_kind(&g.status)) {
                        self.selected = id;
                        self.detail_started = Instant::now();
                        self.last_detail_kind = kind;
                    }
                }
            }
            _ => {}
        }
    }

    /// Starts the detail fade again when the selected game switches between
    /// coarse states (not installed / downloading / installed / launching /
    /// running / failed); pause and resume keep the same state.
    fn sync_detail_kind(&mut self, now: Instant) {
        let Some(kind) = self.game(self.selected).map(|g| status_kind(&g.status)) else {
            return;
        };
        if kind != self.last_detail_kind {
            self.last_detail_kind = kind;
            self.detail_started = now;
        }
    }

    fn filtered(&self) -> Vec<&Game> {
        let query = self.search.trim().to_lowercase();
        self.games
            .iter()
            .filter(|game| {
                if !query.is_empty() && !game.name.to_lowercase().contains(&query) {
                    return false;
                }
                self.filter.matches(game)
            })
            .collect()
    }

    // -- view -------------------------------------------------------------

    pub fn view(&self, tokens: Tokens, now: Instant) -> Element<'_, Message> {
        let now_secs = if self.paused_any() { self.frozen_secs } else { theme::now_secs() };
        let list = container(self.list_pane(tokens, now_secs))
            .width(Length::Fixed(356.0))
            .height(Length::Fill);
        let detail = container(self.detail_pane(tokens, now_secs, now))
            .width(Length::Fill)
            .height(Length::Fill);
        row![list, detail].height(Length::Fill).into()
    }

    fn list_pane(&self, tokens: Tokens, now_secs: f32) -> Element<'_, Message> {
        let filtered = self.filtered();
        let count_label = if filtered.len() == self.games.len() {
            format!("{} games", self.games.len())
        } else {
            format!("{} of {} games", filtered.len(), self.games.len())
        };

        let head = column![
            text("Library")
                .size(24)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text(count_label).size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(3);

        // Search pill: text input with overlaid search icon and clear button.
        let input = text_input("Search library", &self.search)
            .on_input(Message::SearchChanged)
            .padding(theme::padding4(14.0, 40.0, 14.0, 42.0))
            .size(14)
            .width(Length::Fill)
            .style(theme::input_style::search(tokens));
        let search_icon = container(icon(icons::SEARCH, 18.0, theme::color::muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(theme::padding4(0.0, 0.0, 0.0, 14.0))
            .align_y(Alignment::Center)
            .align_x(Alignment::Start);
        let mut search_layers: Vec<Element<'_, Message>> = vec![input.into(), search_icon.into()];
        if !self.search.is_empty() {
            let clear = AnimatedButton::new(icon(icons::CLOSE, 15.0, theme::color::muted))
                .width(Length::Fixed(30.0))
                .height(Length::Fixed(30.0))
                .padding(0)
                .clip_radius(theme::PILL)
                .on_press(Message::SearchCleared)
                .style(theme::button_style::icon);
            search_layers.push(
                container(container(clear).padding(theme::padding4(0.0, 4.0, 0.0, 0.0)))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::End)
                    .align_y(Alignment::Center)
                    .into(),
            );
        }
        let search = stack(search_layers).width(Length::Fill);

        // Filter chips in a wrapping row so "Niet geïnstalleerd" never clips.
        let chips: Vec<Element<'_, Message>> = Filter::ALL
            .iter()
            .map(|filter| {
                let selected = self.filter == *filter;
                let label_color = if selected { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
                // The check always exists in the tree so it really pops in
                // (via the spatial spring) when the chip becomes selected.
                let check: Element<'_, Message> =
                    Pop::new(icon(icons::CHECK, 15.0, move |_t| label_color), selected).into();
                let slot = container(check)
                    .width(if selected { Length::Fixed(15.0) } else { Length::Fixed(0.0) })
                    .clip(true);
                let content = row![
                    slot,
                    text(filter.label())
                        .size(13)
                        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(label_color) }),
                ]
                .spacing(if selected { 6.0 } else { 0.0 })
                .align_y(Alignment::Center);
                AnimatedButton::new(content)
                    .padding(theme::padding4(7.0, 12.0, 7.0, 12.0))
                    .clip_radius(8.0)
                    .on_press(Message::FilterChanged(*filter))
                    .style(theme::button_style::filter_chip(selected, tokens))
                    .into()
            })
            .collect();
        let chip_row = FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill);

        let list_body: Element<'_, Message> = if filtered.is_empty() {
            let reset = AnimatedButton::new(text("Clear filters").size(13))
                .padding(theme::padding4(8.0, 12.0, 8.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::ResetFilters)
                .style(theme::button_style::text(tokens));
            column![
                container(icon(icons::SEARCH, 28.0, theme::color::muted)),
                text("No games found.").size(13).style(|t: &Theme| iced::widget::text::Style {
                    color: Some(theme::color::muted(t))
                }),
                reset,
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .into()
        } else {
            let rows: Vec<Element<'_, Message>> = filtered
                .iter()
                .map(|game| {
                    library_row(
                        &self.art,
                        game,
                        self.selected == game.app_id,
                        self.paused_any(),
                        now_secs,
                        tokens,
                        Message::GameSelected(game.app_id),
                    )
                })
                .collect();
            column(rows).spacing(2).width(Length::Fill).into()
        };

        let list_scroll = scrollable(container(list_body).width(Length::Fill).padding(theme::padding4(0.0, 6.0, 0.0, 0.0)))
            .height(Length::Fill)
            .style(theme::scrollable_style);

        column![head, container(search).padding(theme::padding4(4.0, 0.0, 0.0, 0.0)), container(chip_row).padding(theme::padding4(0.0, 0.0, 0.0, 0.0)), container(list_scroll).height(Length::Fill).padding(theme::padding4(4.0, 0.0, 0.0, 0.0))]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(theme::padding4(22.0, 14.0, 10.0, 22.0))
            .into()
    }

    fn detail_pane(&self, tokens: Tokens, now_secs: f32, now: Instant) -> Element<'_, Message> {
        let Some(game) = self.selected() else {
            return theme::space(Length::Fill, Length::Fill).into();
        };

        // Hero: cover art, a bottom-heavy scrim, status chip and title.
        let chip_overlay = container(container(status_chip_hero(&game.status, tokens)).padding(16))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Start)
            .align_y(Alignment::Start);
        let scrim = container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_t: &Theme| container::Style {
                background: Some(theme::surface::hero_scrim()),
                border: iced::Border { radius: 20.0.into(), ..iced::Border::default() },
                ..container::Style::default()
            });
        let title_block = container(
            column![
                text(game.name.clone())
                    .size(30)
                    .font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT })
                    .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::hex(0xffffff)) }),
                text({
                    let parts: Vec<&str> = [game.genre.as_str(), game.developer.as_str()]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect();
                    parts.join(" · ")
                })
                .size(13)
                .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::hex(0xd2d2dc)) }),
            ]
            .spacing(4),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Start)
        .align_y(Alignment::End)
        .padding(theme::padding4(0.0, 22.0, 18.0, 22.0));
        let hero_image: Element<'_, Message> = match self.art.hero(game) {
            Some(handle) => image(handle)
                .width(Length::Fill)
                .height(Length::Fixed(252.0))
                .content_fit(ContentFit::Cover)
                .border_radius(20.0)
                .into(),
            None => theme::space(Length::Fill, Length::Fixed(252.0)).into(),
        };
        let hero = container(
            stack![hero_image, scrim, chip_overlay, title_block]
                .width(Length::Fill)
                .height(Length::Fixed(252.0)),
        )
        .width(Length::Fill)
        .height(Length::Fixed(252.0))
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(iced::Background::Color(theme::hex(0x111111))),
            border: iced::Border { radius: 20.0.into(), ..iced::Border::default() },
            shadow: iced::Shadow { color: iced::Color { a: 0.35, ..iced::Color::BLACK }, offset: iced::Vector::new(0.0, 10.0), blur_radius: 30.0 },
            ..container::Style::default()
        });

        // Action row.
        let launching = self.is_launching(game.app_id);
        let primary: Element<'_, Message> = if launching {
            let spinner = Spinner::new(18.0, theme::ON_SURFACE_VARIANT).track_visible(false).thickness(2.2).view();
            AnimatedButton::new(row![spinner, text("Starting…").size(15)].spacing(8).align_y(Alignment::Center))
                .disabled(true)
                .padding(theme::padding4(15.0, 26.0, 15.0, 26.0))
                .clip_radius(theme::PILL)
                .style(theme::button_style::filled(tokens))
                .into()
        } else {
            let (label, icon_bytes): (&str, &'static [u8]) = match &game.status {
                InstallStatus::Running => ("Stop", icons::STOP),
                InstallStatus::Installed { .. } => ("Play", icons::PLAY),
                InstallStatus::Installing { .. } | InstallStatus::Paused { .. } => ("View download", icons::DOWNLOADS),
                InstallStatus::Queued => ("Queued", icons::CLOCK),
                _ => ("Install", icons::DOWNLOADS),
            };
            let queued = matches!(game.status, InstallStatus::Queued);
            let (fg, style_is_tonal) = if queued { (tokens.on_secondary_container(), true) } else { (tokens.on_primary(), false) };
            let content = row![icon(icon_bytes, 18.0, move |_t| fg), text(label).size(15)].spacing(8).align_y(Alignment::Center);
            let mut button = AnimatedButton::new(content)
                .padding(theme::padding4(15.0, 26.0, 15.0, 26.0))
                .clip_radius(theme::PILL)
                .on_press(Message::PrimaryAction(game.app_id));
            button = if style_is_tonal { button.style(theme::button_style::tonal(tokens)) } else { button.style(theme::button_style::filled(tokens)) };
            button.into()
        };
        let properties = AnimatedButton::new(
            row![
                icon(icons::INFO, 18.0, move |_t| tokens.on_secondary_container()),
                text("Properties").size(15),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(15.0, 24.0, 15.0, 24.0))
        .clip_radius(theme::PILL)
        .on_press(Message::PropertiesRequested(game.app_id))
        .style(theme::button_style::tonal(tokens));
        let actions = row![primary, properties].spacing(10).align_y(Alignment::Center);

        // Inline download card.
        let dl_block: Option<Element<'_, Message>> = match &game.status {
            InstallStatus::Installing { progress } | InstallStatus::Paused { progress } => {
                let paused = matches!(game.status, InstallStatus::Paused { .. });
                let pct_color = if paused { theme::WARNING } else { tokens.primary() };
                let header = row![
                    text("Downloading").size(14).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    theme::space(Length::Fill, Length::Shrink),
                    text(format!("{}%", progress.percent_floor()))
                        .size(15)
                        .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT })
                        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(pct_color) }),
                ]
                .align_y(Alignment::Center);
                let (pause_label, pause_icon, fg) = if paused {
                    ("Resume", icons::PLAY, tokens.on_secondary_container())
                } else {
                    ("Pause", icons::PAUSE, tokens.on_secondary_container())
                };
                let pause_btn = AnimatedButton::new(
                    row![icon(pause_icon, 18.0, move |_t| fg), text(pause_label).size(14)].spacing(8).align_y(Alignment::Center),
                )
                .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                .clip_radius(theme::PILL)
                .on_press(Message::PauseToggled(game.app_id))
                .style(theme::button_style::tonal(tokens));
                let cancel_btn = AnimatedButton::new(
                    row![icon(icons::CLOSE, 18.0, |_t| theme::ERROR), text("Cancel").size(14)].spacing(8).align_y(Alignment::Center),
                )
                .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                .clip_radius(theme::PILL)
                .on_press(Message::CancelRequested(game.app_id))
                .style(theme::button_style::outlined_danger);
                Some(
                    container(
                        column![
                            header,
                            install_progress(progress, &game.size_label, paused, now_secs, tokens),
                            row![pause_btn, cancel_btn].spacing(8),
                        ]
                        .spacing(12),
                    )
                    .width(Length::Fill)
                    .padding(theme::padding4(16.0, 18.0, 16.0, 18.0))
                    .style(theme::surface::row)
                    .into(),
                )
            }
            _ => None,
        };

        let show_path = match &game.status {
            InstallStatus::Installed { install_dir, .. } => install_dir.display().to_string(),
            InstallStatus::Installing { .. } | InstallStatus::Paused { .. } => self.install_dir.clone(),
            _ => "—".to_string(),
        };

        let info_cells: Vec<Element<'_, Message>> = vec![
            info_cell("App ID", &game.app_id.0.to_string()),
            info_cell("Size", &game.size_label),
            info_cell("Playtime", &game.playtime),
            info_cell("Last played", &game.last_played),
        ];
        let info_row = FlowRow::new(info_cells, 10.0).line_spacing(10.0).width(Length::Fill);
        let path_cell = container(
            column![
                text("Install folder").size(11).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                text(show_path)
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                    .width(Length::Fill),
            ]
            .spacing(3),
        )
        .width(Length::Fill)
        .padding(theme::padding4(11.0, 14.0, 11.0, 14.0))
        .style(theme::surface::row);

        let depots_block: Option<Element<'_, Message>> = if game.depots.is_empty() {
            None
        } else {
            let mut depots_children: Vec<Element<'_, Message>> = Vec::new();
            depots_children.push(
                text("Depots").size(14).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }).into(),
            );
            if let Some(intro) = &game.depots_intro {
                depots_children.push(
                    text(intro.clone())
                        .size(12)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                        .width(Length::Fill)
                        .into(),
                );
            }
            let mut depots_col: Vec<Element<'_, Message>> = Vec::new();
            for depot in &game.depots {
                let depot_row = row![
                    text(depot.id.to_string()).size(12).font(iced::Font::MONOSPACE).style(move |_t: &Theme| iced::widget::text::Style { color: Some(tokens.primary()) }),
                    text(depot.name.clone()).size(13),
                    theme::space(Length::Fill, Length::Shrink),
                    text(depot.note.clone()).size(12).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                depots_col.push(
                    container(depot_row)
                        .width(Length::Fill)
                        .padding(theme::padding4(8.0, 0.0, 8.0, 0.0))
                        .into(),
                );
            }
            depots_children.push(column(depots_col).spacing(0).width(Length::Fill).into());
            Some(
                container(column(depots_children).spacing(4).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(14.0, 16.0, 10.0, 16.0))
                    .style(theme::surface::row)
                    .into(),
            )
        };

        let mut detail: Vec<Element<'_, Message>> = Vec::new();
        detail.push(hero.into());
        detail.push(container(actions).padding(theme::padding4(18.0, 0.0, 0.0, 0.0)).into());
        if let Some(block) = dl_block {
            detail.push(container(block).padding(theme::padding4(2.0, 0.0, 0.0, 0.0)).into());
        }
        if !game.description.is_empty() {
            detail.push(
                text(game.description.clone())
                    .size(14)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .width(Length::Fill)
                    .into(),
            );
        }
        detail.push(info_row.into());
        detail.push(path_cell.into());
        if let Some(depots) = depots_block {
            detail.push(depots);
        }

        let content = container(column(detail).spacing(16).width(Length::Fill))
            .width(Length::Fill)
            .max_width(860.0);

        // Fade the right-hand details in whenever another game is picked (or
        // the game moves to a new state), so the pane never snaps.
        let p = motion::eased(self.detail_started, DETAIL_FADE, Curve::EmphDecel, now).clamp(0.0, 1.0);
        let content = Zoom::new(content).fade(p, theme::SURFACE).clip_pad(48.0);

        scrollable(container(content).width(Length::Fill).padding(theme::padding4(24.0, 28.0, 36.0, 28.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrollable_style)
            .into()
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

fn status_kind(status: &InstallStatus) -> u8 {
    match status {
        InstallStatus::NotInstalled => 0,
        InstallStatus::Queued => 1,
        InstallStatus::Installing { .. } | InstallStatus::Paused { .. } => 2,
        InstallStatus::Installed { .. } => 3,
        InstallStatus::Launching => 4,
        InstallStatus::Running => 5,
        InstallStatus::Failed { .. } => 6,
    }
}

fn info_cell<'a>(label: &'static str, value: &str) -> Element<'a, Message> {
    container(
        column![
            text(label).size(11).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            text(value.to_string())
                .size(13)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .width(Length::Fill),
        ]
        .spacing(3),
    )
    .width(Length::Fixed(160.0))
    .padding(theme::padding4(11.0, 14.0, 11.0, 14.0))
    .style(theme::surface::row)
    .into()
}
