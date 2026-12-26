//! Screenshots screen: pick a game and look at its local screenshots
//! (RustySteam captures and the screenshots of the official Steam client).
//!
//! The screen has two views. One game shows a big viewer with a filmstrip,
//! a details panel and a grid with the other shots. "All games" groups the
//! shots per game and has a search field.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use iced::widget::{button, column, container, grid, image, responsive, row, scrollable, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use crate::data::art;
use crate::data::model::{fmt_disk_bytes, AppId, Screenshot};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

/// How many cards one game shows in the "All games" overview. The rest is
/// one click away with "Open game".
const OVERVIEW_LIMIT: usize = 10;
const THUMB_WIDTH: f32 = 116.0;
const THUMB_HEIGHT: f32 = 65.0;

#[derive(Debug, Clone)]
pub enum Message {
    /// Show the screenshots of this game.
    ChooseGame(AppId),
    /// Show the screenshots of every game, grouped per game.
    ChooseAll,
    /// Search text of the "All games" view changed.
    QueryChanged(String),
    /// Read the screenshot folder again.
    Refresh,
    /// Show this screenshot in the big viewer.
    Select(usize),
    /// Show the previous screenshot of this game.
    Prev,
    /// Show the next screenshot of this game.
    Next,
    /// Open the screenshot folder of this game in the file manager.
    OpenFolder,
    /// Open the folder that holds the selected screenshot.
    ShowInFolder,
    /// Open the selected screenshot in the default image viewer.
    OpenScreenshot,
}

/// State of the Screenshots screen while the app runs.
pub struct State {
    /// The game whose screenshots are shown. `None` shows every game.
    pub game: Option<AppId>,
    pub items: Vec<Screenshot>,
    pub loading: bool,
    pub selected: usize,
    /// Screenshot lists per game, so the overview and the chip counts stay
    /// in sync with what the backend sent.
    pub cache: HashMap<AppId, Vec<Screenshot>>,
    /// Games whose list is requested but has not arrived yet.
    pub pending: HashSet<AppId>,
    /// Search text of the "All games" view.
    pub query: String,
    /// True after an "All games" load finished at least once.
    pub overview_loaded: bool,
    /// Cached image handles, so iced can reuse the decoded texture.
    art: art::ArtCache,
}

impl State {
    pub fn new() -> Self {
        Self {
            game: None,
            items: Vec::new(),
            loading: false,
            selected: 0,
            cache: HashMap::new(),
            pending: HashSet::new(),
            query: String::new(),
            overview_loaded: false,
            art: art::ArtCache::new(),
        }
    }

    /// Apply the screenshot list the backend sent. Handles for screenshots
    /// that are no longer in the new list are dropped, the same way
    /// `library`/`store` forget art that scrolled out of view.
    pub fn apply(&mut self, app_id: AppId, items: Vec<Screenshot>) {
        let had_pending = !self.pending.is_empty();
        self.pending.remove(&app_id);
        self.cache.insert(app_id, items.clone());
        if self.game == Some(app_id) {
            for old in &self.items {
                if !items.iter().any(|item| item.path == old.path) {
                    self.art.forget(&old.path);
                }
            }
            self.items = items;
            self.loading = false;
            if self.selected >= self.items.len() {
                self.selected = 0;
            }
        }
        // A whole-library load is done when the last requested game arrives,
        // even when the user opened one game in the meantime.
        if had_pending && self.pending.is_empty() {
            self.overview_loaded = true;
        }
    }

    /// Show all screenshots, grouped per game.
    pub fn show_all(&mut self) {
        self.game = None;
        self.items.clear();
        self.selected = 0;
        self.loading = false;
    }

    /// Show one game. A cached list shows at once; the backend refreshes it.
    pub fn open_game(&mut self, app_id: AppId) {
        self.game = Some(app_id);
        self.items = self.cache.get(&app_id).cloned().unwrap_or_default();
        self.selected = 0;
        self.loading = self.items.is_empty();
    }

    /// The selected screenshot of the open game, when there is one.
    pub fn current(&self) -> Option<&Screenshot> {
        if self.items.is_empty() {
            return None;
        }
        self.items.get(self.selected.min(self.items.len() - 1))
    }

    /// Move the selection with wrap-around.
    pub fn step(&mut self, delta: isize) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        let current = self.selected.min(len - 1) as isize;
        self.selected = (current + delta).rem_euclid(len as isize) as usize;
    }

    /// How many screenshots a game has, when its list is known.
    pub fn count(&self, app_id: AppId) -> Option<usize> {
        self.cache.get(&app_id).map(Vec::len)
    }

    /// Total number of known screenshots across all games.
    pub fn total_known(&self) -> usize {
        self.cache.values().map(Vec::len).sum()
    }

    /// True while the "All games" view is loading and has nothing to show yet.
    pub fn overview_loading(&self) -> bool {
        !self.pending.is_empty() && self.total_known() == 0
    }

}

fn medium() -> iced::Font {
    iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }
}

fn text_color(color: Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_t| iced::widget::text::Style { color: Some(color) }
}

fn panel_style(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(theme::SURFACE_CONTAINER)),
        text_color: Some(theme::ON_SURFACE),
        border: Border { radius: radius.into(), ..Border::default() },
        ..container::Style::default()
    }
}

fn source_label(shot: &Screenshot) -> &str {
    if shot.source.trim().is_empty() {
        "Screenshot"
    } else {
        shot.source.as_str()
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Split a unix time into (year, month, day, hour, minute) in UTC.
fn unix_parts(ts: u64) -> (i64, u32, u32, u32, u32) {
    let secs = ts as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = (rem / 3600) as u32;
    let minute = ((rem % 3600) / 60) as u32;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day, hour, minute)
}

fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

fn fmt_taken_long(ts: u64) -> String {
    if ts == 0 {
        return "Unknown".to_string();
    }
    let (year, month, day, hour, minute) = unix_parts(ts);
    format!("{day} {} {year}, {hour:02}:{minute:02} UTC", month_name(month))
}

fn fmt_taken_short(ts: u64) -> String {
    if ts == 0 {
        return "Unknown date".to_string();
    }
    let (_year, month, day, hour, minute) = unix_parts(ts);
    format!("{day} {} · {hour:02}:{minute:02}", month_name(month))
}

/// Pill with a translucent dark background for text over a screenshot.
fn overlay_pill<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(Color::BLACK, 0.66))),
            text_color: Some(Color::WHITE),
            border: Border { radius: theme::PILL.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn header_button<'a>(label: &'static str, icon_bytes: &'static [u8], message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(
        row![
            icon(icon_bytes, 16.0, move |_t| tokens.on_secondary_container()),
            text(label).size(13).style(text_color(tokens.on_secondary_container())),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(message)
    .style(theme::button_style::tonal(tokens))
    .into()
}

fn chip_style(active: bool, tokens: Tokens, _theme: &Theme, status: button::Status) -> button::Style {
    if active {
        button::Style {
            background: Some(Background::Color(tokens.secondary_container())),
            text_color: tokens.on_secondary_container(),
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    } else {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered { theme::SURFACE_HIGHEST } else { theme::SURFACE_HIGH })),
            text_color: theme::ON_SURFACE_VARIANT,
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    }
}

fn game_chip<'a>(
    label: String,
    count: Option<usize>,
    active: bool,
    message: Message,
    tokens: Tokens,
) -> Element<'a, Message> {
    let fg = if active { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT };
    let mut content: Vec<Element<'a, Message>> =
        vec![text(label).size(13).font(if active { medium() } else { iced::Font::DEFAULT }).style(text_color(fg)).into()];
    if let Some(count) = count {
        content.push(
            text(count.to_string())
                .size(12)
                .style(text_color(theme::with_alpha(fg, 0.85)))
                .into(),
        );
    }
    AnimatedButton::new(row(content).spacing(6).align_y(Alignment::Center))
        .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
        .clip_radius(16.0)
        .on_press(message)
        .style(move |t: &Theme, status| chip_style(active, tokens, t, status))
        .into()
}

fn game_chips<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut chips: Vec<Element<'a, Message>> = Vec::new();
    let total = state.total_known();
    let all_count = if total > 0 { Some(total) } else { None };
    chips.push(game_chip(
        "All games".to_string(),
        all_count,
        state.game.is_none(),
        Message::ChooseAll,
        tokens,
    ));
    for game in library.all_games() {
        let count = state.count(game.app_id);
        let active = state.game == Some(game.app_id);
        if !active && count.unwrap_or(0) == 0 {
            continue;
        }
        chips.push(game_chip(
            game.name.clone(),
            count.filter(|n| *n > 0),
            active,
            Message::ChooseGame(game.app_id),
            tokens,
        ));
    }
    FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill).into()
}

fn arrow_style(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(theme::with_alpha(Color::BLACK, if hovered { 0.80 } else { 0.55 }))),
        text_color: Color::WHITE,
        border: Border { radius: theme::PILL.into(), ..Border::default() },
        ..button::Style::default()
    }
}

fn thumb_style(active: bool, tokens: Tokens, _theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(if active {
            theme::SURFACE_HIGH
        } else if hovered {
            theme::SURFACE_CONTAINER
        } else {
            Color::TRANSPARENT
        })),
        text_color: theme::ON_SURFACE,
        border: Border {
            color: if active { tokens.primary() } else { Color::TRANSPARENT },
            width: 2.0,
            radius: 12.0.into(),
        },
        shadow: if hovered {
            iced::Shadow {
                color: theme::with_alpha(Color::BLACK, 0.35),
                offset: iced::Vector::new(0.0, 2.0),
                blur_radius: 8.0,
            }
        } else {
            iced::Shadow::default()
        },
        ..button::Style::default()
    }
}

fn card_button_style() -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered { theme::SURFACE_HIGH } else { Color::TRANSPARENT })),
            text_color: theme::ON_SURFACE,
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    }
}

fn detail_row<'a>(label: &'static str, value: String) -> Element<'a, Message> {
    row![
        text(label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        text(value).size(13).font(medium()).style(text_color(theme::ON_SURFACE)),
    ]
    .spacing(10)
    .align_y(Alignment::Start)
    .width(Length::Fill)
    .into()
}

/// Small caption above a value in the details panel.
fn field_block<'a>(label: &'static str, value: String, muted_value: bool) -> Element<'a, Message> {
    let color = if muted_value { theme::ON_SURFACE_VARIANT } else { theme::ON_SURFACE };
    column![
        text(label).size(11).font(medium()).style(text_color(theme::ON_SURFACE_VARIANT)),
        text(value).size(12).style(text_color(color)).width(Length::Fill),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}

/// One screenshot as a large card: picture, date, size. Clicking it selects
/// the shot (in one game) or opens the game (in the overview).
fn screenshot_card<'a>(state: &'a State, shot: &'a Screenshot, on_press: Message, image_height: f32) -> Element<'a, Message> {
    let content = column![
        image(state.art.file(&shot.path))
            .width(Length::Fill)
            .height(Length::Fixed(image_height))
            .content_fit(ContentFit::Cover)
            .border_radius(16.0),
        row![
            text(fmt_taken_short(shot.taken_unix)).size(12).style(text_color(theme::ON_SURFACE)),
            theme::space(Length::Fill, Length::Shrink),
            text(fmt_disk_bytes(shot.size_bytes)).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    AnimatedButton::new(content)
        .width(Length::Fill)
        .padding(0)
        .clip_radius(16.0)
        .on_press(on_press)
        .style(card_button_style())
        .into()
}

fn loading_panel<'a>(message: &'static str) -> Element<'a, Message> {
    container(text(message).size(13).style(text_color(theme::ON_SURFACE_VARIANT)))
        .width(Length::Fill)
        .padding(theme::padding4(22.0, 24.0, 22.0, 24.0))
        .style(panel_style(24.0))
        .into()
}

fn note_panel<'a>(message: String) -> Element<'a, Message> {
    container(text(message).size(13).style(text_color(theme::ON_SURFACE_VARIANT)))
        .width(Length::Fill)
        .padding(theme::padding4(22.0, 24.0, 22.0, 24.0))
        .style(panel_style(24.0))
        .into()
}

fn empty_panel<'a>(title: &str) -> Element<'a, Message> {
    container(
        container(
            column![
                icon(icons::SCREENSHOT, 34.0, |_t| theme::ON_SURFACE_VARIANT),
                text(title.to_string()).size(17).font(medium()).style(text_color(theme::ON_SURFACE)),
                text("Press F12 while a game is running to save a screenshot. Screenshots of the official Steam client show up here too.")
                    .size(13)
                    .style(text_color(theme::ON_SURFACE_VARIANT))
                    .align_x(Alignment::Center),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .max_width(540.0),
    )
    .width(Length::Fill)
    .padding(theme::padding4(32.0, 32.0, 32.0, 32.0))
    .align_x(Alignment::Center)
    .style(panel_style(24.0))
    .into()
}

/// The big viewer, the filmstrip and "More from this game".
fn viewer_card<'a>(
    state: &'a State,
    game_title: &'a str,
    shot: &'a Screenshot,
    selected: usize,
    stage_height: f32,
    tokens: Tokens,
) -> Element<'a, Message> {
    let count = state.items.len();
    let main_image: Element<'a, Message> = image(state.art.file(&shot.path))
        .width(Length::Fill)
        .height(Length::Fixed(stage_height))
        .content_fit(ContentFit::Cover)
        .border_radius(18.0)
        .into();
    let scrim: Element<'a, Message> = container(theme::space(Length::Fill, Length::Fixed(stage_height)))
        .width(Length::Fill)
        .height(Length::Fixed(stage_height))
        .style(|_t: &Theme| container::Style {
            background: Some(theme::surface::hero_scrim()),
            border: Border { radius: 18.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into();
    let badge = overlay_pill(
        row![
            icon(icons::SCREENSHOT, 14.0, |_| Color::WHITE),
            text(game_title.to_string())
                .size(12)
                .font(medium())
                .style(text_color(Color::WHITE)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    );
    let counter = overlay_pill(
        text(format!("{} / {}", selected + 1, count))
            .size(13)
            .font(medium())
            .style(text_color(Color::WHITE)),
    );
    let top_row = row![badge, theme::space(Length::Fill, Length::Shrink), counter]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    let bottom_row = row![
        text(shot.file_name.clone())
            .size(13)
            .font(medium())
            .style(text_color(Color::WHITE))
            .width(Length::Fill),
        text(format!("{} · {}", fmt_disk_bytes(shot.size_bytes), source_label(shot)))
            .size(12)
            .style(text_color(theme::ON_SURFACE)),
    ]
    .spacing(12)
    .align_y(Alignment::End)
    .width(Length::Fill);
    let overlay: Element<'a, Message> = container(
        column![
            top_row,
            theme::space(Length::Fill, Length::Shrink),
            bottom_row,
        ]
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fixed(stage_height))
    .padding(theme::padding4(16.0, 16.0, 16.0, 16.0))
    .into();

    let mut layers: Vec<Element<'a, Message>> = vec![main_image, scrim, overlay];
    if count > 1 {
        let prev = AnimatedButton::new(icon(icons::BACK, 18.0, |_| Color::WHITE))
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::Prev)
            .style(arrow_style);
        let next = AnimatedButton::new(icon(icons::CHEVRON_RIGHT, 18.0, |_| Color::WHITE))
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::Next)
            .style(arrow_style);
        let arrows: Element<'a, Message> = container(
            row![prev, theme::space(Length::Fill, Length::Shrink), next]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(stage_height))
        .align_y(Alignment::Center)
        .padding(theme::padding4(0.0, 10.0, 0.0, 10.0))
        .into();
        layers.push(arrows);
    }
    let stage = stack(layers)
        .width(Length::Fill)
        .height(Length::Fixed(stage_height));

    let mut thumbs: Vec<Element<'a, Message>> = Vec::new();
    for (index, item) in state.items.iter().enumerate() {
        let active = index == selected;
        let thumb = AnimatedButton::new(
            image(state.art.file(&item.path))
                .width(Length::Fixed(THUMB_WIDTH))
                .height(Length::Fixed(THUMB_HEIGHT))
                .content_fit(ContentFit::Cover)
                .border_radius(10.0),
        )
        .padding(2)
        .clip_radius(12.0)
        .on_press(Message::Select(index))
        .style(move |t: &Theme, status| thumb_style(active, tokens, t, status));
        thumbs.push(thumb.into());
    }
    let film = FlowRow::new(thumbs, 8.0).line_spacing(8.0).width(Length::Fill);

    container(column![stage, film].spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(12)
        .style(panel_style(24.0))
        .into()
}

/// Details panel and the "About this folder" note.
fn side_panel<'a>(game_title: &'a str, shot: &'a Screenshot, tokens: Tokens) -> Element<'a, Message> {
    let folder = Path::new(&shot.path)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = source_label(shot);
    let source_pill = container(
        text(source.to_string())
            .size(11)
            .font(medium())
            .style(text_color(tokens.on_primary_container())),
    )
    .padding(theme::padding4(4.0, 10.0, 4.0, 10.0))
    .style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(tokens.primary_container())),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    });
    let source_row: Element<'a, Message> = row![
        text("Source").size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        source_pill,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into();
    let divider: Element<'a, Message> = container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(theme::surface::divider)
        .into();
    let show_button = AnimatedButton::new(
        row![
            icon(icons::FOLDER, 16.0, move |_| tokens.on_primary()),
            text("Show in folder")
                .size(14)
                .font(medium())
                .style(text_color(tokens.on_primary())),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::ShowInFolder)
    .style(theme::button_style::filled(tokens));
    let open_button = AnimatedButton::new(
        row![
            text("Open screenshot")
                .size(14)
                .font(medium())
                .style(text_color(tokens.on_secondary_container())),
            icon(icons::EXTERNAL, 16.0, move |_| tokens.on_secondary_container()),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenScreenshot)
    .style(theme::button_style::tonal(tokens));

    let details = container(
        column![
            text("Details").size(20).font(medium()).style(text_color(theme::ON_SURFACE)),
            detail_row("Game", game_title.to_string()),
            detail_row("Captured", fmt_taken_long(shot.taken_unix)),
            detail_row("File size", fmt_disk_bytes(shot.size_bytes)),
            source_row,
            divider,
            field_block("FILE NAME", shot.file_name.clone(), false),
            field_block("FOLDER", folder, true),
            column![show_button, open_button].spacing(8).width(Length::Fill),
        ]
        .spacing(12)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(20)
    .style(panel_style(24.0));

    let tip = container(
        column![
            text("About this folder").size(15).font(medium()).style(text_color(theme::ON_SURFACE)),
            text("RustySteam saves a capture when you press F12 in a game. Screenshots from the official Steam client land in the same list.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(20)
    .style(panel_style(24.0));

    column![details, tip].spacing(16).width(Length::Fill).into()
}

/// "More from this game": a grid with the other screenshots.
fn more_section<'a>(state: &'a State, game_title: &'a str, selected: usize) -> Element<'a, Message> {
    let mut cards: Vec<Element<'a, Message>> = Vec::new();
    for (index, item) in state.items.iter().enumerate() {
        if index == selected {
            continue;
        }
        cards.push(screenshot_card(state, item, Message::Select(index), 150.0));
    }
    let header = row![
        text(format!("More from {game_title}"))
            .size(22)
            .font(medium())
            .style(text_color(theme::ON_SURFACE)),
        text(format!("{} screenshots", state.items.len()))
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    column![
        header,
        grid(cards).fluid(240.0).spacing(16).height(Length::Shrink),
    ]
    .spacing(12)
    .width(Length::Fill)
    .into()
}

/// One game: loading state, empty state, or the viewer with its details.
fn game_body<'a>(state: &'a State, game_title: &'a str, tokens: Tokens, width: f32) -> Element<'a, Message> {
    if state.items.is_empty() {
        if state.loading {
            return loading_panel("Loading screenshots…");
        }
        return empty_panel(&format!("No screenshots yet for {game_title}"));
    }
    let selected = state.selected.min(state.items.len() - 1);
    let shot = &state.items[selected];
    let wide = width >= 960.0;
    let viewer_width = if wide { (width - 344.0).max(360.0) } else { width };
    let stage_width = (viewer_width - 24.0).max(280.0);
    let stage_height = (stage_width * 9.0 / 16.0).clamp(220.0, 620.0);
    let viewer = viewer_card(state, game_title, shot, selected, stage_height, tokens);
    let side = side_panel(game_title, shot, tokens);
    let top: Element<'a, Message> = if wide {
        row![
            container(viewer).width(Length::Fill),
            container(side).width(Length::Fixed(320.0)),
        ]
        .spacing(24)
        .align_y(Alignment::Start)
        .width(Length::Fill)
        .into()
    } else {
        column![viewer, side].spacing(16).width(Length::Fill).into()
    };
    let mut children: Vec<Element<'a, Message>> = vec![top];
    if state.items.len() > 1 {
        children.push(more_section(state, game_title, selected));
    }
    column(children).spacing(20).width(Length::Fill).into()
}

fn overview_badge_style(tokens: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(tokens.primary_container())),
        text_color: Some(tokens.on_primary_container()),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

/// All games: screenshots grouped per game, with the search filter applied.
fn overview_body<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let games = library.all_games();
    if games.is_empty() {
        return note_panel("Sign in to see your games.".to_string());
    }
    if state.overview_loading() {
        return loading_panel("Looking for screenshots…");
    }
    let query = state.query.trim().to_lowercase();
    let mut sections: Vec<Element<'a, Message>> = Vec::new();
    for game in games {
        let Some(items) = state.cache.get(&game.app_id) else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let name_matches = !query.is_empty() && game.name.to_lowercase().contains(&query);
        let shown: Vec<(usize, &Screenshot)> = if query.is_empty() || name_matches {
            items.iter().enumerate().collect()
        } else {
            items
                .iter()
                .enumerate()
                .filter(|(_, shot)| shot.file_name.to_lowercase().contains(&query))
                .collect()
        };
        if shown.is_empty() {
            continue;
        }
        let total = items.len();
        let mut cards: Vec<Element<'a, Message>> = Vec::new();
        for (_, item) in shown.iter().take(OVERVIEW_LIMIT) {
            cards.push(screenshot_card(state, item, Message::ChooseGame(game.app_id), 150.0));
        }
        let initial = game
            .name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string());
        let badge = container(
            text(initial)
                .size(13)
                .font(medium())
                .style(text_color(tokens.on_primary_container())),
        )
        .width(Length::Fixed(28.0))
        .height(Length::Fixed(28.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(overview_badge_style(tokens));
        let count_label = if query.is_empty() || name_matches {
            format!("{total} shots")
        } else {
            format!("{} of {total} shots", shown.len())
        };
        let count_pill = container(
            text(count_label)
                .size(11)
                .font(medium())
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        )
        .padding(theme::padding4(4.0, 10.0, 4.0, 10.0))
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 8.0.into(), ..Border::default() },
            ..container::Style::default()
        });
        let open_button = AnimatedButton::new(
            row![
                text("Open game").size(13).font(medium()).style(text_color(tokens.primary())),
                icon(icons::CHEVRON_RIGHT, 16.0, move |_| tokens.primary()),
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 8.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press(Message::ChooseGame(game.app_id))
        .style(theme::button_style::text(tokens));
        let header = row![
            badge,
            text(game.name.clone())
                .size(18)
                .font(medium())
                .style(text_color(theme::ON_SURFACE)),
            count_pill,
            theme::space(Length::Fill, Length::Shrink),
            open_button,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        sections.push(
            column![
                header,
                grid(cards).fluid(240.0).spacing(16).height(Length::Shrink),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into(),
        );
    }
    if sections.is_empty() {
        if query.is_empty() {
            return empty_panel("No screenshots yet");
        }
        return note_panel(format!("No screenshots match \"{}\".", state.query.trim()));
    }
    column(sections).spacing(24).width(Length::Fill).into()
}

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let selected_game = state.game.and_then(|id| library.game(id));
    let subtitle = match selected_game {
        Some(game) => format!("{} · local screenshots", game.name),
        None => "Every capture from RustySteam and Steam, in one place".to_string(),
    };
    let title_col = column![
        text("Screenshots").size(24).font(medium()),
        text(subtitle).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(3)
    .width(Length::Fill);
    let mut actions: Vec<Element<'a, Message>> = Vec::new();
    if state.game.is_none() {
        actions.push(
            text_input("Search screenshots", &state.query)
                .on_input(Message::QueryChanged)
                .padding(theme::padding4(9.0, 14.0, 9.0, 14.0))
                .size(13)
                .width(Length::Fixed(240.0))
                .style(theme::input_style::search(tokens))
                .into(),
        );
    }
    if state.game.is_some() {
        actions.push(header_button("Open folder", icons::FOLDER, Message::OpenFolder, tokens));
    }
    actions.push(header_button("Refresh", icons::SYNC, Message::Refresh, tokens));
    let header = container(
        row![title_col, row(actions).spacing(8).align_y(Alignment::Center)]
            .spacing(14)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 12.0, 28.0));

    // The body rebuilds with its real width: wide windows show the viewer and
    // the details side by side, narrow windows stack them.
    let body: Element<'a, Message> = responsive(move |size| {
        let mut children: Vec<Element<'a, Message>> = vec![game_chips(state, library, tokens)];
        if state.game.is_none() {
            children.push(overview_body(state, library, tokens));
        } else {
            let game_title = selected_game.map(|game| game.name.as_str()).unwrap_or("This game");
            children.push(game_body(state, game_title, tokens, size.width));
        }
        column(children).spacing(16).width(Length::Fill).into()
    })
    .width(Length::Fill)
    .into();

    let scroll = scrollable(
        container(container(body).width(Length::Fill).max_width(1400.0))
            .width(Length::Fill)
            .padding(theme::padding4(4.0, 28.0, 32.0, 28.0))
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);
    column![header, scroll].width(Length::Fill).height(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(name: &str, taken: u64) -> Screenshot {
        Screenshot {
            path: format!("C:\\Pictures\\RustySteam\\1\\{name}"),
            file_name: name.to_string(),
            taken_unix: taken,
            size_bytes: 1_000_000,
            source: "RustySteam".to_string(),
        }
    }

    #[test]
    fn dates_are_printed_in_utc() {
        assert_eq!(fmt_taken_long(0), "Unknown");
        assert_eq!(fmt_taken_short(0), "Unknown date");
        assert_eq!(fmt_taken_long(86_400), "2 Jan 1970, 00:00 UTC");
        assert_eq!(fmt_taken_short(86_400 + 3_660), "2 Jan · 01:01");
    }

    #[test]
    fn overview_cache_counts_and_completion() {
        let mut state = State::new();
        state.show_all();
        let one = AppId(1);
        let two = AppId(2);
        state.pending.insert(one);
        state.pending.insert(two);
        assert!(state.overview_loading());
        state.apply(one, vec![shot("a.png", 10), shot("b.png", 20)]);
        assert_eq!(state.count(one), Some(2));
        assert_eq!(state.total_known(), 2);
        // There is something to show now, so the loading note goes away.
        assert!(!state.overview_loading());
        assert!(!state.overview_loaded);
        state.apply(two, Vec::new());
        assert!(state.pending.is_empty());
        assert!(!state.overview_loading());
        assert!(state.overview_loaded);
        assert_eq!(state.count(two), Some(0));
    }

    #[test]
    fn a_single_game_refresh_does_not_fake_an_overview_load() {
        let mut state = State::new();
        let game = AppId(3);
        state.open_game(game);
        // No pending set was filled, so this is a one-game request.
        assert!(state.pending.is_empty());
        state.apply(game, vec![shot("one.png", 5)]);
        assert!(!state.overview_loaded);
        assert_eq!(state.items.len(), 1);
    }

    #[test]
    fn opening_a_game_uses_the_cache_and_selection_wraps() {
        let mut state = State::new();
        let game = AppId(7);
        state.cache.insert(game, vec![shot("a.png", 1), shot("b.png", 2), shot("c.png", 3)]);
        state.open_game(game);
        assert_eq!(state.items.len(), 3);
        assert!(!state.loading);
        assert_eq!(state.current().map(|item| item.file_name.as_str()), Some("a.png"));
        state.step(-1);
        assert_eq!(state.current().map(|item| item.file_name.as_str()), Some("c.png"));
        state.step(1);
        assert_eq!(state.current().map(|item| item.file_name.as_str()), Some("a.png"));
    }
}
