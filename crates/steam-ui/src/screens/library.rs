//! Library screen: filterable list on the left, rich detail panel on the
//! right. The games themselves live in `steam-backend`; this screen keeps
//! only what the view needs (search text, filter, selection, the detail
//! fade clock) and shows the latest snapshot the backend sent. The
//! Downloads screen and the detail panel read from this same state.

use std::cell::Cell;
use std::collections::HashSet;
use std::time::Instant;

use iced::widget::{column, container, grid, image, mouse_area, responsive, row, scrollable, stack, text, text_input};
use iced::{mouse, Alignment, Background, Border, ContentFit, Element, Length, Theme};

use crate::data::art;
use crate::data::model::{AppId, CompletedItem, Game, InstallStatus, LibrarySnapshot};
use crate::icons::{self, icon};
use crate::motion::{self, Curve, DETAIL_FADE};
use crate::screens::achievements;
use crate::theme::{self, Tokens};
use crate::widgets::clip::Clip;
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

/// How the filtered game list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    LastPlayed,
    Playtime,
    Installed,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Name, Sort::LastPlayed, Sort::Playtime, Sort::Installed];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Name => "Name",
            Sort::LastPlayed => "Last played",
            Sort::Playtime => "Playtime",
            Sort::Installed => "Installed",
        }
    }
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
            Filter::Installed => {
                game.status.is_installed_or_better()
                    || game.status.is_verifying()
                    || matches!(game.status, InstallStatus::Updating { .. })
            }
            Filter::Downloading => matches!(
                game.status,
                InstallStatus::Installing { .. }
                    | InstallStatus::Paused { .. }
                    | InstallStatus::Updating { .. }
                    | InstallStatus::Queued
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
    /// The sort order of the list changed.
    SortChanged(Sort),
    /// The filter menu button was clicked.
    ToggleFilterPanel,
    /// The sort menu button was clicked.
    ToggleSortPanel,
    GameSelected(AppId),
    PrimaryAction(AppId),
    PauseToggled(AppId),
    CancelRequested(AppId),
    PropertiesRequested(AppId),
    /// Start the game through the official Steam client.
    LaunchViaSteam(AppId),
    /// Open the Steam Workshop of this game.
    OpenWorkshop(AppId),
    /// An action in the "most recent achievements" block.
    Achievements(achievements::Message),
    /// Wheel / trackpad scroll of the game list (positive scrolls down).
    ListScrolled(f32),
    ListBarPressed,
    ListBarReleased,
    /// Cursor moved over the list scrollbar (y is relative to the list top).
    ListBarDragged(f32),
}

/// Fixed row geometry of the library list. The list is drawn as a window of
/// visible rows (no renderer translation), so cover images stay clipped to the
/// list area on every renderer.
const ROW_H: f32 = 74.0;
const ROW_GAP: f32 = 2.0;
const LIST_BOTTOM: f32 = 6.0;
const BAR_INSET: f32 = 8.0;

fn list_content_height(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * ROW_H + (count - 1) as f32 * ROW_GAP + LIST_BOTTOM
    }
}

/// Returns (max offset, thumb height, drag span) for the list scrollbar.
fn list_bar_geometry(count: usize, view_h: f32) -> (f32, f32, f32) {
    let total = list_content_height(count);
    let max = (total - view_h).max(0.0);
    let track = (view_h - 2.0 * BAR_INSET).max(1.0);
    let ratio = if total > 0.0 { (view_h / total).clamp(0.0, 1.0) } else { 1.0 };
    let thumb = (track * ratio).max(24.0).min(track);
    (max, thumb, (track - thumb).max(0.0))
}

fn scroll_delta(delta: mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => -y * ROW_H,
        mouse::ScrollDelta::Pixels { y, .. } => -y,
    }
}

/// Sentinel for "no detail state seen yet": the library starts empty until
/// the backend sends its first snapshot.
const NO_KIND: u8 = u8::MAX;

pub struct State {
    games: Vec<Game>,
    selected: AppId,
    search: String,
    filter: Filter,
    sort: Sort,
    /// Filter / sort menus under their buttons are open.
    filter_open: bool,
    sort_open: bool,
    /// Queued downloads in the order the backend starts them.
    queue: Vec<AppId>,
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
    /// Installed games whose folder ships the Steam client library; the
    /// detail pane offers "Launch via Steam" for them.
    steamworks: HashSet<AppId>,
    /// Own installed games that have a newer build on Steam.
    updates: HashSet<AppId>,
    /// Top row offset of the library list and whether the scrollbar is held.
    list_offset: f32,
    list_drag: bool,
    /// Height of the list viewport, filled in by the view.
    list_view_h: Cell<f32>,
}

impl State {
    pub fn new() -> Self {
        Self {
            games: Vec::new(),
            selected: AppId(0),
            search: String::new(),
            filter: Filter::All,
            sort: Sort::Name,
            filter_open: false,
            sort_open: false,
            queue: Vec::new(),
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
            steamworks: HashSet::new(),
            updates: HashSet::new(),
            list_offset: 0.0,
            list_drag: false,
            list_view_h: Cell::new(0.0),
        }
    }

    pub fn art(&self) -> &art::ArtCache {
        &self.art
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    /// Every game in the library (used by pickers on other screens).
    pub fn all_games(&self) -> &[Game] {
        &self.games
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
        // Drop Steam-library flags of games that are no longer installed.
        let installed: HashSet<AppId> = self
            .games
            .iter()
            .filter(|game| matches!(game.status, InstallStatus::Installed { .. }))
            .map(|game| game.app_id)
            .collect();
        self.steamworks.retain(|id| installed.contains(id));
        self.updates = snapshot.updates.into_iter().collect();
        self.updates.retain(|id| installed.contains(id));
        self.queue = snapshot.queue;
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
        self.games.iter().any(|g| {
            matches!(
                g.status,
                InstallStatus::Installing { .. }
                    | InstallStatus::Verifying { .. }
                    | InstallStatus::Updating { .. }
                    | InstallStatus::Launching
            )
        }) || now.saturating_duration_since(self.detail_started) < DETAIL_FADE
    }

    pub fn paused_any(&self) -> bool {
        self.games.iter().any(|g| matches!(g.status, InstallStatus::Paused { .. }))
    }

    /// The game currently downloading (running or paused), if any.
    pub fn active_download(&self) -> Option<&Game> {
        self.games.iter().find(|g| g.status.is_downloading())
    }

    /// The game whose files are being checked right now, if any.
    pub fn verifying(&self) -> Option<&Game> {
        self.games.iter().find(|g| g.status.is_verifying())
    }

    /// True while work keeps going in the background: a download, a file
    /// check, or a running game (its saves upload after it stops). Closing
    /// the window then hides to the tray instead of quitting.
    pub fn has_background_work(&self) -> bool {
        self.games.iter().any(|g| {
            matches!(
                g.status,
                InstallStatus::Installing { .. }
                    | InstallStatus::Verifying { .. }
                    | InstallStatus::Updating { .. }
                    | InstallStatus::Launching
                    | InstallStatus::Running
            )
        })
    }

    pub fn queued(&self) -> Vec<&Game> {
        let mut ordered: Vec<&Game> = self
            .queue
            .iter()
            .filter_map(|id| self.game(*id))
            .filter(|game| game.status == InstallStatus::Queued)
            .collect();
        // Games queued before the backend sent their queue position go last.
        for game in self.games.iter().filter(|game| game.status == InstallStatus::Queued) {
            if !ordered.iter().any(|found| found.app_id == game.app_id) {
                ordered.push(game);
            }
        }
        ordered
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
                    InstallStatus::Installing { .. }
                        | InstallStatus::Paused { .. }
                        | InstallStatus::Updating { .. }
                        | InstallStatus::Queued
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

    /// Remember whether an installed game uses the official Steam client
    /// (the backend checked its folder for the Steam library file).
    pub fn set_steamworks(&mut self, app_id: AppId, yes: bool) {
        if yes {
            self.steamworks.insert(app_id);
        } else {
            self.steamworks.remove(&app_id);
        }
    }

    pub fn clear_steamworks(&mut self) {
        self.steamworks.clear();
    }

    /// True when Steam has a newer build of this installed game.
    pub fn has_update(&self, id: AppId) -> bool {
        self.updates.contains(&id)
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::SearchChanged(value) => {
                self.search = value;
                self.list_offset = 0.0;
            }
            Message::SearchCleared => {
                self.search.clear();
                self.list_offset = 0.0;
            }
            Message::ResetFilters => {
                self.search.clear();
                self.filter = Filter::All;
                self.filter_open = false;
                self.sort_open = false;
                self.list_offset = 0.0;
            }
            Message::FilterChanged(filter) => {
                self.filter = filter;
                self.filter_open = false;
                self.list_offset = 0.0;
            }
            Message::SortChanged(sort) => {
                self.sort = sort;
                self.sort_open = false;
                self.list_offset = 0.0;
            }
            Message::ToggleFilterPanel => {
                self.filter_open = !self.filter_open;
                self.sort_open = false;
            }
            Message::ToggleSortPanel => {
                self.sort_open = !self.sort_open;
                self.filter_open = false;
            }
            Message::ListScrolled(delta) => {
                let max = (list_content_height(self.filtered().len()) - self.list_view_h.get()).max(0.0);
                self.list_offset = (self.list_offset + delta).clamp(0.0, max);
            }
            Message::ListBarPressed => self.list_drag = true,
            Message::ListBarReleased => self.list_drag = false,
            Message::ListBarDragged(y) => {
                if self.list_drag {
                    let view_h = self.list_view_h.get();
                    let (max, thumb, span) = list_bar_geometry(self.filtered().len(), view_h);
                    if max > 0.0 && span > 0.0 {
                        let pos = (y - BAR_INSET - thumb * 0.5).clamp(0.0, span);
                        self.list_offset = (pos / span) * max;
                    }
                }
            }
            Message::GameSelected(id) if id != self.selected => {
                if let Some(kind) = self.game(id).map(|g| status_kind(&g.status)) {
                    self.selected = id;
                    self.detail_started = Instant::now();
                    self.last_detail_kind = kind;
                }
            }
            Message::GameSelected(_) => {}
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
        let mut list: Vec<&Game> = self
            .games
            .iter()
            .filter(|game| {
                if !query.is_empty() && !game.name.to_lowercase().contains(&query) {
                    return false;
                }
                self.filter.matches(game)
            })
            .collect();
        let by_name = |a: &Game, b: &Game| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.app_id.0.cmp(&b.app_id.0))
        };
        match self.sort {
            Sort::Name => list.sort_by(|a, b| by_name(a, b)),
            Sort::LastPlayed => list.sort_by(|a, b| {
                b.last_played_unix
                    .cmp(&a.last_played_unix)
                    .then_with(|| by_name(a, b))
            }),
            Sort::Playtime => list.sort_by(|a, b| {
                b.playtime_minutes
                    .cmp(&a.playtime_minutes)
                    .then_with(|| by_name(a, b))
            }),
            Sort::Installed => list.sort_by(|a, b| {
                b.installed_unix
                    .cmp(&a.installed_unix)
                    .then_with(|| by_name(a, b))
            }),
        }
        list
    }

    // -- view -------------------------------------------------------------

    pub fn view<'a>(
        &'a self,
        tokens: Tokens,
        now: Instant,
        ach_state: &'a achievements::State,
    ) -> Element<'a, Message> {
        let now_secs = if self.paused_any() { self.frozen_secs } else { theme::now_secs() };
        let list = container(self.list_pane(tokens, now_secs))
            .width(Length::Fixed(356.0))
            .height(Length::Fill);
        let detail = container(self.detail_pane(tokens, now_secs, now, ach_state))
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

        // Filter chips live in a menu under a compact "Filter" button so
        // they do not take a lot of room above the list.
        let filter_chips: Vec<Element<'_, Message>> = Filter::ALL
            .iter()
            .map(|filter| {
                let selected = self.filter == *filter;
                let label_color = if selected { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
                // The check always exists in the tree so it really pops in
                // (via the spatial spring) when the chip becomes selected.
                let check: Element<'_, Message> =
                    Pop::new(icon(icons::CHECK, 14.0, move |_t| label_color), selected).into();
                let slot = container(check)
                    .width(if selected { Length::Fixed(14.0) } else { Length::Fixed(0.0) })
                    .clip(true);
                let content = row![
                    slot,
                    text(filter.label())
                        .size(12)
                        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(label_color) }),
                ]
                .spacing(if selected { 5.0 } else { 0.0 })
                .align_y(Alignment::Center);
                AnimatedButton::new(content)
                    .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
                    .clip_radius(8.0)
                    .on_press(Message::FilterChanged(*filter))
                    .style(theme::button_style::filter_chip(selected, tokens))
                    .into()
            })
            .collect();
        let filter_panel = container(FlowRow::new(filter_chips, 6.0).line_spacing(6.0).width(Length::Fill))
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 8.0, 8.0, 8.0))
            .style(theme::surface::low);

        // Sort chips: the order of the list (name, last played, playtime,
        // installed date), also in a menu under a compact button.
        let sort_chips: Vec<Element<'_, Message>> = Sort::ALL
            .iter()
            .map(|sort| {
                let selected = self.sort == *sort;
                let label_color = if selected { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
                let content = text(sort.label())
                    .size(12)
                    .style(move |_t: &Theme| iced::widget::text::Style { color: Some(label_color) });
                AnimatedButton::new(content)
                    .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
                    .clip_radius(8.0)
                    .on_press(Message::SortChanged(*sort))
                    .style(theme::button_style::filter_chip(selected, tokens))
                    .into()
            })
            .collect();
        let sort_panel = container(FlowRow::new(sort_chips, 6.0).line_spacing(6.0).width(Length::Fill))
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 8.0, 8.0, 8.0))
            .style(theme::surface::low);

        let filter_button = AnimatedButton::new(text(format!("Filter: {}", self.filter.label())).size(12))
            .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
            .clip_radius(8.0)
            .on_press(Message::ToggleFilterPanel)
            .style(theme::button_style::filter_chip(self.filter_open || self.filter != Filter::All, tokens));
        let sort_button = AnimatedButton::new(text(format!("Sort: {}", self.sort.label())).size(12))
            .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
            .clip_radius(8.0)
            .on_press(Message::ToggleSortPanel)
            .style(theme::button_style::filter_chip(self.sort_open || self.sort != Sort::Name, tokens));

        let mut controls: Vec<Element<'_, Message>> = vec![
            row![filter_button, sort_button]
                .spacing(6)
                .align_y(Alignment::Center)
                .into(),
        ];
        if self.filter_open {
            controls.push(filter_panel.into());
        } else if self.sort_open {
            controls.push(sort_panel.into());
        }
        let controls = column(controls).spacing(6).width(Length::Fill);

        let list_area: Element<'_, Message> = if filtered.is_empty() {
            let reset = AnimatedButton::new(text("Clear filters").size(13))
                .padding(theme::padding4(8.0, 12.0, 8.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::ResetFilters)
                .style(theme::button_style::text(tokens));
            container(
                column![
                    container(icon(icons::SEARCH, 28.0, theme::color::muted)),
                    text("No games found.").size(13).style(|t: &Theme| iced::widget::text::Style {
                        color: Some(theme::color::muted(t))
                    }),
                    reset,
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .clip(true)
            .into()
        } else {
            // Draw every row that touches the viewport, clipped to the
            // visible part. The partly scrolled-out top row is shifted up
            // and clipped, so rows slide away like a normal scroll instead
            // of popping in or out. No renderer translation is used, so
            // cover images stay clipped to the list area on every renderer.
            responsive(move |size| {
                let view_h = size.height.max(1.0);
                self.list_view_h.set(view_h);
                let count = filtered.len();
                let (max_off, thumb_h, span) = list_bar_geometry(count, view_h);
                let offset = self.list_offset.clamp(0.0, max_off);
                let pitch = ROW_H + ROW_GAP;
                let first = ((offset / pitch).floor() as usize).min(count.saturating_sub(1));

                let mut body: Vec<Element<'_, Message>> = Vec::new();
                let mut cursor_y = 0.0_f32;
                for (index, game) in filtered.iter().enumerate().skip(first) {
                    let top = index as f32 * pitch - offset;
                    if top >= view_h - 0.01 {
                        break;
                    }
                    let hidden_top = (-top).max(0.0);
                    let visible_top = top.max(0.0);
                    let visible_h = (ROW_H - hidden_top).min(view_h - visible_top);
                    if visible_h <= 0.01 {
                        continue;
                    }
                    // Exact gap (or the small space left when a row just
                    // scrolled completely out of view).
                    if visible_top > cursor_y + 0.01 {
                        body.push(theme::space(Length::Fill, Length::Fixed(visible_top - cursor_y)).into());
                    }
                    let row = library_row(
                        &self.art,
                        game,
                        self.selected == game.app_id,
                        self.paused_any(),
                        self.has_update(game.app_id),
                        now_secs,
                        tokens,
                        Message::GameSelected(game.app_id),
                    );
                    let element: Element<'_, Message> = if visible_h < ROW_H - 0.01 {
                        Clip::new(row).offset(hidden_top).height(visible_h).into()
                    } else {
                        row
                    };
                    body.push(element);
                    cursor_y = visible_top + visible_h;
                }
                let rows = column(body).spacing(0).width(Length::Fill);
                let clipped = container(rows)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(theme::padding4(0.0, 18.0, 0.0, 0.0))
                    .clip(true);

                let overlay: Element<'_, Message> = if max_off > 0.0 {
                    let top = if max_off > 0.0 { (offset / max_off) * span } else { 0.0 };
                    let thumb = container(theme::space(Length::Fixed(6.0), Length::Fixed(thumb_h)))
                        .style(|_t: &Theme| container::Style {
                            background: Some(Background::Color(theme::SURFACE_HIGHEST)),
                            border: Border { radius: 4.0.into(), ..Border::default() },
                            ..container::Style::default()
                        });
                    let bar_column = column![
                        theme::space(Length::Fill, Length::Fixed(BAR_INSET + top)),
                        container(thumb)
                            .width(Length::Fill)
                            .align_x(Alignment::End)
                            .padding(theme::padding4(0.0, 4.0, 0.0, 0.0)),
                    ]
                    .width(Length::Fixed(14.0));
                    let bar = mouse_area(
                        container(bar_column)
                            .width(Length::Fixed(14.0))
                            .height(Length::Fill)
                            .align_y(Alignment::Start),
                    )
                    .on_press(Message::ListBarPressed)
                    .on_release(Message::ListBarReleased)
                    .on_move(|point| Message::ListBarDragged(point.y))
                    .interaction(mouse::Interaction::Grab);
                    container(bar)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(Alignment::End)
                        .into()
                } else {
                    theme::space(Length::Fill, Length::Fill).into()
                };

                let area = stack![clipped, overlay].width(Length::Fill).height(Length::Fill);
                mouse_area(area)
                    .on_scroll(|delta| Message::ListScrolled(scroll_delta(delta)))
                    .into()
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        };

        column![head, container(search).padding(theme::padding4(4.0, 0.0, 0.0, 0.0)), controls, container(list_area).height(Length::Fill).padding(theme::padding4(2.0, 0.0, 0.0, 0.0))]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(theme::padding4(22.0, 14.0, 10.0, 22.0))
            .into()
    }

    fn detail_pane<'a>(
        &'a self,
        tokens: Tokens,
        now_secs: f32,
        now: Instant,
        ach_state: &'a achievements::State,
    ) -> Element<'a, Message> {
        // The pane rebuilds with its real width, so the hero art and the
        // details use all the room on a maximized window.
        responsive(move |size| self.detail_pane_sized(tokens, now_secs, now, ach_state, size.width))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn detail_pane_sized<'a>(
        &'a self,
        tokens: Tokens,
        now_secs: f32,
        now: Instant,
        ach_state: &'a achievements::State,
        avail_width: f32,
    ) -> Element<'a, Message> {
        let content_width = (avail_width - 66.0).max(320.0);
        let hero_height = (content_width / 2.6).clamp(252.0, 460.0);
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
                .height(Length::Fixed(hero_height))
                .content_fit(ContentFit::Cover)
                .border_radius(20.0)
                .into(),
            None => theme::space(Length::Fill, Length::Fixed(hero_height)).into(),
        };
        let hero = container(
            stack![hero_image, scrim, chip_overlay, title_block]
                .width(Length::Fill)
                .height(Length::Fixed(hero_height)),
        )
        .width(Length::Fill)
        .height(Length::Fixed(hero_height))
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
            let has_update = self.has_update(game.app_id);
            let (label, icon_bytes): (&str, &'static [u8]) = match &game.status {
                InstallStatus::Running => ("Stop", icons::STOP),
                InstallStatus::Installed { .. } if has_update => ("Update", icons::SYNC),
                InstallStatus::Installed { .. } => ("Play", icons::PLAY),
                InstallStatus::Installing { .. } | InstallStatus::Paused { .. } | InstallStatus::Updating { .. } => {
                    ("View download", icons::DOWNLOADS)
                }
                InstallStatus::Verifying { .. } => ("Checking files…", icons::CHECK),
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
        // Installed games that ship the Steam client library get a second way
        // to start: through the official Steam client, so online play,
        // invites, the overlay and anti-cheat work.
        let show_steam = matches!(game.status, InstallStatus::Installed { .. })
            && self.steamworks.contains(&game.app_id);
        let workshop_button = AnimatedButton::new(
            row![
                icon(icons::WORKSHOP, 18.0, move |_t| tokens.on_secondary_container()),
                text("Workshop").size(15),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(15.0, 24.0, 15.0, 24.0))
        .clip_radius(theme::PILL)
        .on_press(Message::OpenWorkshop(game.app_id))
        .style(theme::button_style::tonal(tokens));
        let mut action_items: Vec<Element<'_, Message>> = vec![primary, properties.into(), workshop_button.into()];
        if show_steam {
            let steam_button = AnimatedButton::new(
                row![
                    icon(icons::EXTERNAL, 18.0, move |_t| tokens.on_secondary_container()),
                    text("Launch via Steam").size(15),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(15.0, 24.0, 15.0, 24.0))
            .clip_radius(theme::PILL)
            .on_press(Message::LaunchViaSteam(game.app_id))
            .style(theme::button_style::tonal(tokens));
            action_items.push(steam_button.into());
        }
        let action_row = row(action_items).spacing(10).align_y(Alignment::Center);
        let actions: Element<'_, Message> = if show_steam {
            column![
                action_row,
                text("Opens the official Steam client for online play, invites and anti-cheat.")
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(8)
            .into()
        } else {
            action_row.into()
        };

        // Inline download card.
        let dl_block: Option<Element<'_, Message>> = match &game.status {
            InstallStatus::Installing { progress } | InstallStatus::Paused { progress } | InstallStatus::Updating { progress } => {
                let paused = matches!(game.status, InstallStatus::Paused { .. });
                let updating = matches!(game.status, InstallStatus::Updating { .. });
                let pct_color = if paused { theme::WARNING } else { tokens.primary() };
                let header = row![
                    text(if updating { "Updating" } else { "Downloading" }).size(14).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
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
                // An update cannot be paused: it only gets a button to stop it.
                let buttons: Element<'_, Message> = if updating {
                    row![cancel_btn].spacing(8).into()
                } else {
                    row![pause_btn, cancel_btn].spacing(8).into()
                };
                Some(
                    container(
                        column![
                            header,
                            install_progress(progress, &game.size_label, paused, now_secs, tokens),
                            buttons,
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
            InstallStatus::Installing { .. }
            | InstallStatus::Verifying { .. }
            | InstallStatus::Updating { .. }
            | InstallStatus::Paused { .. } => self.install_dir.clone(),
            _ => "—".to_string(),
        };

        let info_cells: Vec<Element<'_, Message>> = vec![
            info_cell("App ID", &game.app_id.0.to_string()),
            info_cell("Size", &game.size_label),
            info_cell("Playtime", &game.playtime),
            info_cell("Last played", &game.last_played),
        ];
        let info_row = grid(info_cells).columns(4).spacing(10).height(Length::Shrink);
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
        if let Some(block) = achievements::recent_view(ach_state, game.app_id, tokens) {
            detail.push(block.map(Message::Achievements));
        }
        if let Some(depots) = depots_block {
            detail.push(depots);
        }

        let content = container(column(detail).spacing(16).width(Length::Fill))
            .width(Length::Fill)
            .max_width(1400.0);

        // Fade the right-hand details in whenever another game is picked (or
        // the game moves to a new state), so the pane never snaps.
        let p = motion::eased(self.detail_started, DETAIL_FADE, Curve::EmphDecel, now).clamp(0.0, 1.0);
        let content = Zoom::new(content).fade(p, theme::SURFACE).clip_pad(48.0);

        scrollable(
            container(content)
                .width(Length::Fill)
                .padding(theme::padding4(24.0, 38.0, 36.0, 28.0))
                .align_x(Alignment::Center),
        )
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
        InstallStatus::Installing { .. }
        | InstallStatus::Verifying { .. }
        | InstallStatus::Updating { .. }
        | InstallStatus::Paused { .. } => 2,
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
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 14.0, 11.0, 14.0))
    .style(theme::surface::row)
    .into()
}
