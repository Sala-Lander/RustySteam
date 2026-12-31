mod downloads_screen;
mod game_screen;
mod home_screen;
mod library_screen;
mod parts;
mod workshop_screen;

use iced::widget::container;
use iced::{Alignment, Background, Element, Length, Size, Theme};

use crate::data::model::{Account, AppId, Friend, Game, InstallStatus, WorkshopSort};
use crate::screens::library;
use crate::screens::workshop;
use crate::theme::Tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    Up,
    Down,
    Left,
    Right,
    Accept,

    Secondary,

    Tertiary,
    Back,
    PrevTab,
    NextTab,

    Menu,
}

#[derive(Debug, Clone)]
pub enum Message {
    Action(UiAction),

    Press(usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Library,
    Workshop,
    Downloads,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Home, Tab::Library, Tab::Workshop, Tab::Downloads];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Home => "Home",
            Tab::Library => "Library",
            Tab::Workshop => "Workshop",
            Tab::Downloads => "Downloads",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Library,
    Game,
    Downloads,
    Workshop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryFilter {
    All,
    Installed,
    Updates,
}

impl LibraryFilter {
    pub const ALL: [LibraryFilter; 3] = [LibraryFilter::All, LibraryFilter::Installed, LibraryFilter::Updates];

    pub fn label(self) -> &'static str {
        match self {
            LibraryFilter::All => "All",
            LibraryFilter::Installed => "Installed",
            LibraryFilter::Updates => "Updates",
        }
    }

    fn matches(self, game: &Game, library: &library::State) -> bool {
        match self {
            LibraryFilter::All => true,
            LibraryFilter::Installed => {
                game.status.is_installed_or_better()
                    || game.status.is_verifying()
                    || matches!(game.status, InstallStatus::Updating { .. })
            }
            LibraryFilter::Updates => library.has_update(game.app_id),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkshopFilter {
    All,
    Installed,
    Other,
}

impl WorkshopFilter {
    pub const ALL: [WorkshopFilter; 3] = [WorkshopFilter::All, WorkshopFilter::Installed, WorkshopFilter::Other];

    pub fn label(self) -> &'static str {
        match self {
            WorkshopFilter::All => "All games",
            WorkshopFilter::Installed => "Installed",
            WorkshopFilter::Other => "Not installed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {

    Exit,

    Tab(Tab),

    Primary(AppId),

    OpenStore(AppId),

    OpenScreenshots(AppId),

    WorkshopFor(AppId),
    PauseAll,
    PauseToggle(AppId),

    Cancel(AppId),

    WorkshopRefresh,
    WorkshopSort(WorkshopSort),
    WorkshopToggleSubscribe(u64),
    WorkshopDownload(u64),
}

pub struct Ctx<'a> {
    pub library: &'a library::State,
    pub workshop: &'a workshop::State,
    pub friends: &'a [Friend],
    pub account: Option<&'a Account>,
}

pub(crate) fn recent_games(library: &library::State) -> Vec<&Game> {
    let mut games: Vec<&Game> = library.games().iter().collect();
    games.sort_by(|a, b| b.last_played_unix.cmp(&a.last_played_unix));
    games
}

pub(crate) fn filtered_games<'a>(library: &'a library::State, filter: LibraryFilter, sort_desc: bool) -> Vec<&'a Game> {
    let mut games: Vec<&Game> = library
        .games()
        .iter()
        .filter(|game| filter.matches(game, library))
        .collect();
    games.sort_by_cached_key(|game| game.name.to_lowercase());
    if sort_desc {
        games.reverse();
    }
    games
}

pub(crate) fn grid_rows(n: usize, cols: usize) -> Vec<usize> {
    let cols = cols.max(1);
    let mut rows = Vec::new();
    let mut left = n;
    while left > 0 {
        let take = left.min(cols);
        rows.push(take);
        left -= take;
    }
    rows
}

fn home_rows(games: usize) -> Vec<usize> {
    let mut rows = vec![Tab::ALL.len()];
    if games > 0 {

        rows.push(3);
        rows.push(games);
    }
    rows
}

fn library_rows(filtered: usize) -> Vec<usize> {

    let mut rows = vec![Tab::ALL.len(), LibraryFilter::ALL.len() + 1];
    rows.extend(grid_rows(filtered, 5));
    rows
}

fn game_rows() -> Vec<usize> {

    vec![1, 4, 2]
}

pub(crate) fn game_badge(game: &Game, library: &library::State) -> Option<parts::Badge> {
    if library.has_update(game.app_id) {
        Some(parts::Badge::Update)
    } else {
        match game.status {
            InstallStatus::Installed { .. } | InstallStatus::Running | InstallStatus::Launching => {
                Some(parts::Badge::Installed)
            }
            InstallStatus::NotInstalled | InstallStatus::Failed { .. } => Some(parts::Badge::NotInstalled),
            _ => None,
        }
    }
}

pub(crate) fn game_meta(game: &Game) -> String {
    if game.playtime == "—" || game.playtime.is_empty() {
        game.genre.clone()
    } else {
        format!("{} · {}", game.playtime, game.genre)
    }
}

pub(crate) fn download_percent(game: &Game) -> u32 {
    match &game.status {
        InstallStatus::Installing { progress }
        | InstallStatus::Verifying { progress }
        | InstallStatus::Updating { progress }
        | InstallStatus::Paused { progress } => progress.percent_floor(),
        _ => 0,
    }
}

pub(crate) fn play_label(game: &Game, library: &library::State) -> (&'static str, &'static [u8]) {
    match game.status {
        InstallStatus::Running => ("Stop", crate::icons::CLOSE),
        InstallStatus::Launching => ("Launching…", crate::icons::PLAY),
        InstallStatus::Installed { .. } => {
            if library.has_update(game.app_id) {
                ("Update", crate::icons::DOWNLOADS)
            } else {
                ("Play", crate::icons::PLAY)
            }
        }
        InstallStatus::NotInstalled | InstallStatus::Failed { .. } => ("Install", crate::icons::DOWNLOADS),
        InstallStatus::Queued
        | InstallStatus::Installing { .. }
        | InstallStatus::Verifying { .. }
        | InstallStatus::Updating { .. }
        | InstallStatus::Paused { .. } => ("Downloading…", crate::icons::DOWNLOADS),
    }
}

pub(crate) fn download_pauseable(game: &Game) -> bool {
    matches!(
        game.status,
        InstallStatus::Installing { .. } | InstallStatus::Updating { .. } | InstallStatus::Paused { .. }
    )
}

fn downloads_rows(library: &library::State) -> Vec<usize> {
    let mut rows = vec![Tab::ALL.len()];
    match library.active_download() {
        Some(game) => {
            rows.push(1);
            rows.push(if download_pauseable(game) { 2 } else { 1 });
        }
        None => {
            rows.push(0);
            rows.push(0);
        }
    }
    rows
}

fn picker_installed(game: &Game) -> bool {
    matches!(
        game.status,
        InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running
    )
}

pub(crate) fn workshop_picker_games<'a>(library: &'a library::State, filter: WorkshopFilter) -> Vec<&'a Game> {
    let mut games: Vec<&Game> = library
        .games()
        .iter()
        .filter(|game| match filter {
            WorkshopFilter::All => true,
            WorkshopFilter::Installed => picker_installed(game),
            WorkshopFilter::Other => !picker_installed(game),
        })
        .collect();
    games.sort_by_cached_key(|game| (!picker_installed(game), game.name.to_lowercase()));
    games
}

fn workshop_rows(items: usize) -> Vec<usize> {

    let mut rows = vec![Tab::ALL.len(), 5];
    rows.extend(grid_rows(items, 4));
    rows
}

fn workshop_picker_rows(games: usize) -> Vec<usize> {
    let mut rows = vec![Tab::ALL.len(), WorkshopFilter::ALL.len() + 1];
    rows.extend(grid_rows(games, 4));
    rows
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Focus {
    row: usize,
    col: usize,
    memo: Vec<usize>,
}

impl Focus {
    fn new(row: usize, col: usize) -> Self {
        Self { row, col, memo: Vec::new() }
    }

    fn reset_to(&mut self, row: usize, col: usize) {
        self.row = row;
        self.col = col;
        self.memo.clear();
    }

    fn clamp_to(&mut self, rows: &[usize]) {
        if rows.is_empty() || rows.iter().all(|&n| n == 0) {
            self.row = 0;
            self.col = 0;
            return;
        }
        if self.row >= rows.len() {
            self.row = rows.len() - 1;
        }
        if rows[self.row] == 0 {
            let before = (0..self.row).rev().find(|&r| rows[r] > 0);
            let after = (self.row + 1..rows.len()).find(|&r| rows[r] > 0);
            self.row = before.or(after).unwrap_or(0);
        }
        self.col = self.col.min(rows[self.row].saturating_sub(1));
    }

    fn left(&mut self, rows: &[usize]) {
        self.clamp_to(rows);
        if let Some(n) = rows.get(self.row).copied().filter(|&n| n > 0) {
            self.col = (self.col + n - 1) % n;
        }
    }

    fn right(&mut self, rows: &[usize]) {
        self.clamp_to(rows);
        if let Some(n) = rows.get(self.row).copied().filter(|&n| n > 0) {
            self.col = (self.col + 1) % n;
        }
    }

    fn vertical(&mut self, rows: &[usize], up: bool) {
        self.clamp_to(rows);
        if self.memo.len() <= self.row {
            self.memo.resize(self.row + 1, self.col);
        }
        self.memo[self.row] = self.col;
        let mut r = self.row;
        loop {
            if up {
                if r == 0 {
                    break;
                }
                r -= 1;
            } else {
                r += 1;
                if r >= rows.len() {
                    break;
                }
            }
            if rows[r] > 0 {
                self.row = r;
                let want = self.memo.get(r).copied().unwrap_or(self.col);
                self.col = want.min(rows[r] - 1);
                return;
            }
        }
    }

    fn set(&mut self, row: usize, col: usize, rows: &[usize]) {
        self.row = row;
        self.col = col;
        self.clamp_to(rows);
    }

    fn slot(&self) -> (usize, usize) {
        (self.row, self.col)
    }
}

pub struct State {
    screen: Screen,

    return_to: Screen,

    game: Option<AppId>,
    home: Focus,
    library: Focus,
    game_focus: Focus,
    downloads: Focus,
    workshop: Focus,
    workshop_filter: WorkshopFilter,
    workshop_picking: bool,
    filter: LibraryFilter,
    sort_desc: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            screen: Screen::Home,
            return_to: Screen::Home,
            game: None,

            home: Focus::new(1, 0),
            library: Focus::new(2, 0),
            game_focus: Focus::new(1, 0),
            downloads: Focus::new(1, 0),
            workshop: Focus::new(2, 0),
            workshop_filter: WorkshopFilter::All,
            workshop_picking: false,
            filter: LibraryFilter::All,
            sort_desc: false,
        }
    }

    pub fn active_tab(&self) -> Tab {
        match self.screen {
            Screen::Home => Tab::Home,
            Screen::Library => Tab::Library,
            Screen::Workshop => Tab::Workshop,
            Screen::Downloads => Tab::Downloads,
            Screen::Game => match self.return_to {
                Screen::Library => Tab::Library,
                _ => Tab::Home,
            },
        }
    }

    pub fn filter(&self) -> LibraryFilter {
        self.filter
    }

    pub fn sort_desc(&self) -> bool {
        self.sort_desc
    }

    pub fn game(&self) -> Option<AppId> {
        self.game
    }

    pub fn workshop_filter(&self) -> WorkshopFilter {
        self.workshop_filter
    }

    pub fn workshop_picking(&self) -> bool {
        self.workshop_picking
    }

    pub fn art_targets(&self, library: &library::State, workshop_has_game: bool) -> Vec<AppId> {
        let mut ids = Vec::new();
        match self.screen {
            Screen::Home => {
                let recent = recent_games(library);
                if let Some(game) = recent.first() {
                    ids.push(game.app_id);
                }
                let (_, focus_col) = self.focus().slot();
                let start = focus_col.saturating_sub(3).min(recent.len().saturating_sub(4));
                for game in recent.iter().skip(start).take(4) {
                    if !ids.contains(&game.app_id) {
                        ids.push(game.app_id);
                    }
                }
            }
            Screen::Library => {
                let list = filtered_games(library, self.filter, self.sort_desc);
                let (row, col) = self.focus().slot();
                if row >= 2 {
                    let grid_row = row - 2;
                    let focus_index = (grid_row * 5 + col).min(list.len().saturating_sub(1));
                    if let Some(game) = list.get(focus_index) {
                        ids.push(game.app_id);
                    }
                    let first = grid_row.saturating_sub(1) * 5;
                    let last = (first + 10).min(list.len());
                    for game in list.iter().take(last).skip(first) {
                        if !ids.contains(&game.app_id) {
                            ids.push(game.app_id);
                        }
                    }
                } else {
                    for game in list.iter().take(10) {
                        ids.push(game.app_id);
                    }
                }
            }
            Screen::Game => {
                if let Some(id) = self.game {
                    ids.push(id);
                }
            }
            Screen::Workshop => {
                if self.workshop_picking || !workshop_has_game {
                    for game in workshop_picker_games(library, self.workshop_filter).into_iter().take(16) {
                        ids.push(game.app_id);
                    }
                }
            }
            Screen::Downloads => {}
        }
        ids.retain(|id| {
            library
                .game(*id)
                .map(|game| game.cover_path.is_none() || game.hero_path.is_none())
                .unwrap_or(false)
        });
        ids
    }

    fn rows(&self, ctx: &Ctx) -> Vec<usize> {
        match self.screen {
            Screen::Home => home_rows(ctx.library.games().len()),
            Screen::Library => library_rows(filtered_games(ctx.library, self.filter, self.sort_desc).len()),
            Screen::Game => game_rows(),
            Screen::Downloads => downloads_rows(ctx.library),
            Screen::Workshop => {
                if self.workshop_picking || !ctx.workshop.has_game() {
                    workshop_picker_rows(workshop_picker_games(ctx.library, self.workshop_filter).len())
                } else {
                    workshop_rows(ctx.workshop.items().len())
                }
            }
        }
    }

    fn focus(&self) -> &Focus {
        match self.screen {
            Screen::Home => &self.home,
            Screen::Library => &self.library,
            Screen::Game => &self.game_focus,
            Screen::Downloads => &self.downloads,
            Screen::Workshop => &self.workshop,
        }
    }

    fn focus_mut(&mut self) -> &mut Focus {
        match self.screen {
            Screen::Home => &mut self.home,
            Screen::Library => &mut self.library,
            Screen::Game => &mut self.game_focus,
            Screen::Downloads => &mut self.downloads,
            Screen::Workshop => &mut self.workshop,
        }
    }

    fn slot(&mut self, ctx: &Ctx) -> (usize, usize) {
        let rows = self.rows(ctx);
        let focus = self.focus_mut();
        focus.clamp_to(&rows);
        focus.slot()
    }

    pub fn enter(&mut self, ctx: &Ctx) {
        self.screen = Screen::Home;
        self.return_to = Screen::Home;
        let rows = self.rows(ctx);
        self.home.reset_to(1, 0);
        self.home.clamp_to(&rows);
        self.workshop_picking = false;
        self.workshop_filter = WorkshopFilter::All;
        for focus in [&mut self.library, &mut self.game_focus, &mut self.downloads, &mut self.workshop] {
            focus.memo.clear();
        }
    }

    pub fn clamp(&mut self, ctx: &Ctx) {
        let _ = self.slot(ctx);
    }

    pub fn handle(&mut self, action: UiAction, ctx: &Ctx) -> Option<Action> {
        let rows = self.rows(ctx);
        match action {
            UiAction::Up => {
                self.focus_mut().vertical(&rows, true);
                None
            }
            UiAction::Down => {
                self.focus_mut().vertical(&rows, false);
                None
            }
            UiAction::Left => {
                self.focus_mut().left(&rows);
                None
            }
            UiAction::Right => {
                self.focus_mut().right(&rows);
                None
            }
            UiAction::Accept => self.accept(ctx),
            UiAction::Secondary => self.secondary(ctx),
            UiAction::Tertiary => self.tertiary(ctx),
            UiAction::Back => self.back(ctx),
            UiAction::Menu => Some(Action::Exit),
            UiAction::PrevTab => self.cycle_tab(ctx, false),
            UiAction::NextTab => self.cycle_tab(ctx, true),
        }
    }

    pub fn press(&mut self, row: usize, col: usize, ctx: &Ctx) -> Option<Action> {
        let rows = self.rows(ctx);
        self.focus_mut().set(row, col, &rows);
        self.accept(ctx)
    }

    fn accept(&mut self, ctx: &Ctx) -> Option<Action> {
        let (row, col) = self.slot(ctx);
        if row == 0 {
            return Some(self.open_tab(Tab::ALL[col.min(Tab::ALL.len() - 1)], ctx));
        }
        match self.screen {
            Screen::Home => {
                let games: Vec<AppId> = recent_games(ctx.library).iter().map(|g| g.app_id).collect();
                let hero = *games.first()?;
                match row {
                    1 => match col {
                        0 => Some(Action::Primary(hero)),
                        1 => self.open_game(hero, Screen::Home, ctx),
                        _ => Some(self.open_workshop(hero, ctx)),
                    },
                    2 => {
                        let id = *games.get(col)?;
                        self.open_game(id, Screen::Home, ctx)
                    }
                    _ => None,
                }
            }
            Screen::Library => {
                if row == 1 {
                    match col {
                        0 => self.filter = LibraryFilter::All,
                        1 => self.filter = LibraryFilter::Installed,
                        2 => self.filter = LibraryFilter::Updates,
                        _ => self.sort_desc = !self.sort_desc,
                    }
                    self.slot(ctx);
                    None
                } else {
                    let games: Vec<AppId> = filtered_games(ctx.library, self.filter, self.sort_desc)
                        .iter()
                        .map(|g| g.app_id)
                        .collect();
                    let id = *games.get((row - 2) * 5 + col)?;
                    self.open_game(id, Screen::Library, ctx)
                }
            }
            Screen::Game => {
                let id = self.game?;
                match (row, col) {
                    (1, 0) => Some(Action::Primary(id)),
                    (1, 1) => Some(self.open_workshop(id, ctx)),
                    (1, 2) => Some(Action::OpenStore(id)),
                    (1, _) => Some(Action::OpenScreenshots(id)),
                    (2, 0) => Some(self.open_workshop(id, ctx)),
                    (2, _) => Some(self.open_tab(Tab::Downloads, ctx)),
                    _ => None,
                }
            }
            Screen::Downloads => {
                let game = ctx.library.active_download()?;
                let pauseable = download_pauseable(game);
                match (row, col) {
                    (1, 0) => Some(Action::PauseAll),
                    (2, 0) if pauseable => Some(Action::PauseToggle(game.app_id)),
                    (2, _) => Some(Action::Cancel(game.app_id)),
                    _ => None,
                }
            }
            Screen::Workshop => {
                if self.workshop_picking || !ctx.workshop.has_game() {
                    if row == 0 {
                        return Some(self.open_tab(Tab::ALL[col.min(Tab::ALL.len() - 1)], ctx));
                    }
                    if row == 1 {
                        match col {
                            0 => self.workshop_filter = WorkshopFilter::All,
                            1 => self.workshop_filter = WorkshopFilter::Installed,
                            2 => self.workshop_filter = WorkshopFilter::Other,
                            _ => {
                                if ctx.workshop.has_game() {
                                    self.workshop_picking = false;
                                } else {
                                    return Some(self.open_tab(Tab::Home, ctx));
                                }
                            }
                        }
                        self.slot(ctx);
                        return None;
                    }
                    let games = workshop_picker_games(ctx.library, self.workshop_filter);
                    let id = games.get((row - 2) * 4 + col)?.app_id;
                    self.workshop_picking = false;
                    return Some(self.open_workshop(id, ctx));
                }
                if row == 1 {
                    if col == 4 {
                        self.workshop_picking = true;
                        self.workshop.reset_to(1, 0);
                        let rows = self.rows(ctx);
                        self.workshop.clamp_to(&rows);
                        return None;
                    }
                    let sort = [
                        WorkshopSort::Trend,
                        WorkshopSort::MostSubscribed,
                        WorkshopSort::Recent,
                        WorkshopSort::Collections,
                    ][col.min(3)];
                    Some(Action::WorkshopSort(sort))
                } else {
                    let item = ctx.workshop.items().get((row - 2) * 4 + col)?;
                    Some(Action::WorkshopToggleSubscribe(item.id))
                }
            }
        }
    }

    fn secondary(&mut self, ctx: &Ctx) -> Option<Action> {
        let (row, col) = self.slot(ctx);
        if row == 0 {
            return None;
        }
        match self.screen {
            Screen::Home => {
                let games: Vec<AppId> = recent_games(ctx.library).iter().map(|g| g.app_id).collect();
                let id = if row == 1 { *games.first()? } else { *games.get(col)? };
                self.open_game(id, Screen::Home, ctx)
            }
            Screen::Library => {
                let games: Vec<AppId> = filtered_games(ctx.library, self.filter, self.sort_desc)
                    .iter()
                    .map(|g| g.app_id)
                    .collect();
                let id = *games.get((row.saturating_sub(2)) * 5 + col)?;
                self.open_game(id, Screen::Library, ctx)
            }
            Screen::Game => {
                let id = self.game?;
                Some(self.open_workshop(id, ctx))
            }
            Screen::Downloads => {
                let game = ctx.library.active_download()?;
                Some(Action::Cancel(game.app_id))
            }
            Screen::Workshop => {
                if self.workshop_picking || !ctx.workshop.has_game() {
                    return None;
                }
                let item = ctx.workshop.items().get((row.saturating_sub(2)) * 4 + col)?;
                Some(Action::WorkshopDownload(item.id))
            }
        }
    }

    fn tertiary(&mut self, ctx: &Ctx) -> Option<Action> {
        let (row, col) = self.slot(ctx);
        if row == 0 {
            return None;
        }
        match self.screen {
            Screen::Home => {
                let games: Vec<AppId> = recent_games(ctx.library).iter().map(|g| g.app_id).collect();
                let id = if row == 1 { *games.first()? } else { *games.get(col)? };
                Some(self.open_workshop(id, ctx))
            }
            Screen::Library => {
                let games: Vec<AppId> = filtered_games(ctx.library, self.filter, self.sort_desc)
                    .iter()
                    .map(|g| g.app_id)
                    .collect();
                let id = *games.get((row.saturating_sub(2)) * 5 + col)?;
                Some(self.open_workshop(id, ctx))
            }
            Screen::Game => self.game.map(Action::OpenStore),
            Screen::Downloads => None,
            Screen::Workshop => {
                if row == 1 || self.workshop_picking || !ctx.workshop.has_game() {
                    None
                } else {
                    Some(Action::WorkshopRefresh)
                }
            }
        }
    }

    fn back(&mut self, ctx: &Ctx) -> Option<Action> {
        match self.screen {
            Screen::Game => {
                self.screen = self.return_to;
                self.slot(ctx);
                None
            }
            Screen::Home => Some(Action::Exit),
            Screen::Workshop => {
                if self.workshop_picking && ctx.workshop.has_game() {
                    self.workshop_picking = false;
                    let rows = self.rows(ctx);
                    self.workshop.clamp_to(&rows);
                    None
                } else {
                    Some(self.open_tab(Tab::Home, ctx))
                }
            }
            _ => Some(self.open_tab(Tab::Home, ctx)),
        }
    }

    fn open_game(&mut self, id: AppId, from: Screen, ctx: &Ctx) -> Option<Action> {
        self.game = Some(id);
        self.return_to = from;
        self.screen = Screen::Game;
        let rows = self.rows(ctx);
        self.game_focus.reset_to(1, 0);
        self.game_focus.clamp_to(&rows);
        None
    }

    fn open_workshop(&mut self, id: AppId, ctx: &Ctx) -> Action {
        self.workshop_picking = false;
        self.screen = Screen::Workshop;
        let rows = self.rows(ctx);
        self.workshop.reset_to(2, 0);
        self.workshop.clamp_to(&rows);
        Action::WorkshopFor(id)
    }

    pub fn open_tab(&mut self, tab: Tab, ctx: &Ctx) -> Action {
        if tab != Tab::Workshop {
            self.workshop_picking = false;
        }
        self.screen = match tab {
            Tab::Home => Screen::Home,
            Tab::Library => Screen::Library,
            Tab::Workshop => Screen::Workshop,
            Tab::Downloads => Screen::Downloads,
        };
        if self.focus().row == 0 {
            if let Some(index) = Tab::ALL.iter().position(|t| *t == tab) {
                self.focus_mut().col = index;
            }
        }
        self.slot(ctx);
        Action::Tab(tab)
    }

    fn cycle_tab(&mut self, ctx: &Ctx, forward: bool) -> Option<Action> {
        let current = self.active_tab();
        let index = Tab::ALL.iter().position(|t| *t == current).unwrap_or(0);
        let next = if forward {
            (index + 1) % Tab::ALL.len()
        } else {
            (index + Tab::ALL.len() - 1) % Tab::ALL.len()
        };
        let action = self.open_tab(Tab::ALL[next], ctx);
        Some(action)
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

pub fn view<'a>(state: &'a State, ctx: &Ctx<'a>, tokens: Tokens, window: Size) -> Element<'a, Message> {
    let ui = parts::Ui::new(tokens, window);
    let content: Element<'a, Message> = match state.screen {
        Screen::Home => home_screen::view(ui, state, ctx),
        Screen::Library => library_screen::view(ui, state, ctx),
        Screen::Workshop => workshop_screen::view(ui, state, ctx),
        Screen::Downloads => downloads_screen::view(ui, state, ctx),
        Screen::Game => match state.game.and_then(|id| ctx.library.game(id)) {
            Some(_) => game_screen::view(ui, state, ctx),
            None => home_screen::view(ui, state, ctx),
        },
    };
    let inner = container(content)
        .width(ui.fixed(parts::CANVAS_W))
        .height(ui.fixed(parts::CANVAS_H))
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(parts::BG)),
            ..container::Style::default()
        });
    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(parts::BG)),
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn empty_ctx<'a>(
        library: &'a library::State,
        workshop: &'a workshop::State,
        friends: &'a [Friend],
    ) -> Ctx<'a> {
        Ctx { library, workshop, friends, account: None }
    }

    fn game(app_id: u32, name: &str, last_played_unix: u64) -> Game {
        Game {
            app_id: AppId(app_id),
            name: name.to_string(),
            kind: "Game".to_string(),
            developer: String::new(),
            genre: "Strategy".to_string(),
            description: String::new(),
            size_mb: 1024.0,
            size_label: "1.0 GB".to_string(),
            playtime: "2 hr".to_string(),
            last_played: if last_played_unix == 0 { "—".to_string() } else { "Today".to_string() },
            last_played_unix,
            playtime_minutes: 120,
            installed_unix: 0,
            depots: Vec::new(),
            depots_intro: None,
            cover_path: None,
            hero_path: None,
            launch_options: String::new(),
            status: InstallStatus::Installed { install_dir: PathBuf::from("/tmp/game"), size_on_disk_bytes: 1024 },
        }
    }

    fn snapshot(games: Vec<Game>) -> steam_backend::LibrarySnapshot {
        steam_backend::LibrarySnapshot {
            games,
            updates: Vec::new(),
            queue: Vec::new(),
            completed: Vec::new(),
            install_dir: String::new(),
            disk_free_bytes: 0,
            disk_total_bytes: 0,
            disk_used_bytes: 0,
            disk_label: String::new(),
        }
    }

    #[test]
    fn grid_rows_split_items_over_rows_of_five() {
        assert!(grid_rows(0, 5).is_empty());
        assert_eq!(grid_rows(1, 5), vec![1]);
        assert_eq!(grid_rows(5, 5), vec![5]);
        assert_eq!(grid_rows(7, 5), vec![5, 2]);
        assert_eq!(grid_rows(10, 5), vec![5, 5]);
        assert_eq!(grid_rows(9, 4), vec![4, 4, 1]);
    }

    #[test]
    fn screen_rows_follow_the_data() {
        assert_eq!(home_rows(0), vec![4]);
        assert_eq!(home_rows(3), vec![4, 3, 3]);
        assert_eq!(library_rows(0), vec![4, 4]);
        assert_eq!(library_rows(12), vec![4, 4, 5, 5, 2]);
        assert_eq!(workshop_rows(0), vec![4, 5]);
        assert_eq!(workshop_rows(6), vec![4, 5, 4, 2]);
        assert_eq!(workshop_picker_rows(0), vec![4, 4]);
        assert_eq!(workshop_picker_rows(5), vec![4, 4, 4, 1]);
    }

    #[test]
    fn focus_wraps_horizontally() {
        let rows = [4, 3, 5];
        let mut focus = Focus::new(1, 0);
        focus.left(&rows);
        assert_eq!(focus.slot(), (1, 2));
        focus.right(&rows);
        assert_eq!(focus.slot(), (1, 0));
        focus.right(&rows);
        assert_eq!(focus.slot(), (1, 1));
    }

    #[test]
    fn focus_skips_empty_rows_and_remembers_columns() {
        let rows = [4, 0, 5, 0, 2];
        let mut focus = Focus::new(0, 2);
        focus.vertical(&rows, false);
        assert_eq!(focus.slot(), (2, 2));
        focus.vertical(&rows, false);

        assert_eq!(focus.slot(), (4, 1));
        focus.vertical(&rows, true);

        assert_eq!(focus.slot(), (2, 2));
        focus.left(&rows);
        focus.vertical(&rows, true);

        assert_eq!(focus.slot(), (0, 2));
    }

    #[test]
    fn focus_stays_valid_when_rows_shrink() {
        let mut focus = Focus::new(4, 3);
        focus.clamp_to(&[4, 4, 5]);
        assert_eq!(focus.slot(), (2, 3));
        let mut focus = Focus::new(2, 0);
        focus.clamp_to(&[4, 4]);
        assert_eq!(focus.slot(), (1, 0));

        let mut focus = Focus::new(3, 2);
        focus.clamp_to(&[4, 0]);
        assert_eq!(focus.slot(), (0, 2));
    }

    #[test]
    fn home_starts_on_play_and_b_leaves_big_picture() {
        let library = library::State::new();
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.screen, Screen::Home);

        assert_eq!(state.handle(UiAction::Back, &ctx), Some(Action::Exit));
        assert_eq!(state.handle(UiAction::Menu, &ctx), Some(Action::Exit));
    }

    #[test]
    fn tabs_cycle_with_lb_and_rb() {
        let library = library::State::new();
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.handle(UiAction::NextTab, &ctx), Some(Action::Tab(Tab::Library)));
        assert_eq!(state.screen, Screen::Library);
        assert_eq!(state.handle(UiAction::NextTab, &ctx), Some(Action::Tab(Tab::Workshop)));
        assert_eq!(state.handle(UiAction::NextTab, &ctx), Some(Action::Tab(Tab::Downloads)));
        assert_eq!(state.handle(UiAction::NextTab, &ctx), Some(Action::Tab(Tab::Home)));
        assert_eq!(state.handle(UiAction::PrevTab, &ctx), Some(Action::Tab(Tab::Downloads)));

        assert_eq!(state.handle(UiAction::Back, &ctx), Some(Action::Tab(Tab::Home)));
        assert_eq!(state.screen, Screen::Home);
    }

    #[test]
    fn clicking_a_tab_opens_it() {
        let library = library::State::new();
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.press(0, 1, &ctx), Some(Action::Tab(Tab::Library)));
        assert_eq!(state.screen, Screen::Library);
    }

    #[test]
    fn hero_play_runs_the_primary_action_and_details_opens_the_game_page() {
        let mut library = library::State::new();
        library.apply_snapshot(snapshot(vec![
            game(10, "Older Game", 100),
            game(20, "Recent Game", 900),
            game(30, "Never Played", 0),
        ]));
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);

        let recent: Vec<u32> = recent_games(&library).iter().map(|g| g.app_id.0).collect();
        assert_eq!(recent, vec![20, 10, 30]);

        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.handle(UiAction::Accept, &ctx), Some(Action::Primary(AppId(20))));

        assert_eq!(state.handle(UiAction::Right, &ctx), None);
        assert_eq!(state.handle(UiAction::Accept, &ctx), None);
        assert_eq!(state.screen, Screen::Game);
        assert_eq!(state.game(), Some(AppId(20)));
        assert_eq!(state.active_tab(), Tab::Home);

        assert_eq!(state.handle(UiAction::Back, &ctx), None);
        assert_eq!(state.screen, Screen::Home);
        assert_eq!(state.handle(UiAction::Down, &ctx), None);
        assert_eq!(state.handle(UiAction::Accept, &ctx), None);
        assert_eq!(state.screen, Screen::Game);
        assert_eq!(state.game(), Some(AppId(10)));

        assert_eq!(state.handle(UiAction::Back, &ctx), None);
        assert_eq!(state.screen, Screen::Home);
    }

    #[test]
    fn workshop_shortcut_opens_the_workshop_of_the_hero_game() {
        let mut library = library::State::new();
        library.apply_snapshot(snapshot(vec![game(20, "Recent Game", 900)]));
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.handle(UiAction::Tertiary, &ctx), Some(Action::WorkshopFor(AppId(20))));
        assert_eq!(state.screen, Screen::Workshop);

        assert_eq!(state.handle(UiAction::Back, &ctx), Some(Action::Tab(Tab::Home)));
    }

    #[test]
    fn library_filters_and_the_game_page_info_cards() {
        let mut library = library::State::new();
        library.apply_snapshot(snapshot(vec![game(10, "Beta", 0), game(20, "Alpha", 0), game(30, "Gamma", 0)]));
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.press(0, 1, &ctx), Some(Action::Tab(Tab::Library)));
        assert_eq!(state.screen, Screen::Library);

        let names: Vec<String> = filtered_games(&library, LibraryFilter::All, false)
            .iter()
            .map(|g| g.name.clone())
            .collect();
        assert_eq!(names, vec!["Alpha", "Beta", "Gamma"]);
        let names_desc: Vec<String> = filtered_games(&library, LibraryFilter::All, true)
            .iter()
            .map(|g| g.name.clone())
            .collect();
        assert_eq!(names_desc, vec!["Gamma", "Beta", "Alpha"]);

        assert_eq!(filtered_games(&library, LibraryFilter::Installed, false).len(), 3);

        assert!(filtered_games(&library, LibraryFilter::Updates, false).is_empty());

        assert_eq!(state.handle(UiAction::Accept, &ctx), None);
        assert_eq!(state.game(), Some(AppId(20)));
        assert_eq!(state.active_tab(), Tab::Library);

        assert_eq!(state.handle(UiAction::Down, &ctx), None);
        assert_eq!(state.handle(UiAction::Right, &ctx), None);
        assert_eq!(state.handle(UiAction::Accept, &ctx), Some(Action::Tab(Tab::Downloads)));
        assert_eq!(state.screen, Screen::Downloads);
    }

    #[test]
    fn game_page_info_cards_only_stop_on_actions() {
        let mut library = library::State::new();
        library.apply_snapshot(snapshot(vec![game(10, "Alpha", 0)]));
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);

        assert_eq!(state.press(0, 1, &ctx), Some(Action::Tab(Tab::Library)));
        assert_eq!(state.handle(UiAction::Accept, &ctx), None);
        assert_eq!(state.game(), Some(AppId(10)));
        assert_eq!(state.handle(UiAction::Down, &ctx), None);

        assert_eq!(state.handle(UiAction::Right, &ctx), None);
        assert_eq!(state.handle(UiAction::Right, &ctx), None);
        assert_eq!(state.focus().slot(), (2, 0));
        assert_eq!(state.handle(UiAction::Accept, &ctx), Some(Action::WorkshopFor(AppId(10))));
        assert_eq!(state.screen, Screen::Workshop);
    }

    #[test]
    fn updates_can_be_paused_in_big_picture_like_downloads() {
        let progress = crate::data::model::Progress {
            bytes_done: 1,
            bytes_total: 2,
            bytes_per_sec: 0,
        };
        let mut g = game(10, "Game", 0);
        g.status = InstallStatus::Updating { progress: progress.clone() };
        assert!(download_pauseable(&g), "an update can be paused");
        g.status = InstallStatus::Paused { progress: progress.clone() };
        assert!(download_pauseable(&g), "a paused update can be resumed");
        g.status = InstallStatus::Installing { progress };
        assert!(download_pauseable(&g));
    }

    #[test]
    fn downloads_without_active_download_have_no_actions() {
        let library = library::State::new();
        let workshop = workshop::State::new();
        let friends: Vec<Friend> = Vec::new();
        let ctx = empty_ctx(&library, &workshop, &friends);
        let mut state = State::new();
        state.enter(&ctx);
        assert_eq!(state.press(0, 3, &ctx), Some(Action::Tab(Tab::Downloads)));

        assert_eq!(state.handle(UiAction::Down, &ctx), None);
        assert_eq!(state.handle(UiAction::Secondary, &ctx), None);
        assert_eq!(state.handle(UiAction::Tertiary, &ctx), None);

        assert_eq!(state.handle(UiAction::Accept, &ctx), Some(Action::Tab(Tab::Home)));
    }
}
