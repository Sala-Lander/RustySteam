//! Achievements of one game: the full list in the per-game settings tab,
//! and a short "most recent" block under the app info in the library.
//!
//! The list itself is read and changed by the backend (Steam's `Player`
//! service and stats store); this module only shows a snapshot and sends the
//! user's choices back.

use std::collections::HashMap;

use iced::widget::text::Wrapping;
use iced::widget::{column, container, image, progress_bar, row, text};
use iced::{Alignment, Background, Border, ContentFit, Element, Length, Theme};

use crate::data::art::ArtCache;
use crate::data::model::{Achievement, AchievementsSnapshot, AppId, Game};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

#[derive(Debug, Clone)]
pub enum Message {
    /// Filter the list: all, unlocked or locked.
    FilterChanged(Filter),
    /// Read the achievements from Steam again.
    Refresh(AppId),
    /// Unlock or lock one achievement on Steam.
    Toggle { app_id: AppId, internal_name: String, unlocked: bool },
    /// Open the per-game settings on the Achievements tab.
    OpenAll(AppId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Unlocked,
    Locked,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::All, Filter::Unlocked, Filter::Locked];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Unlocked => "Unlocked",
            Filter::Locked => "Locked",
        }
    }

    fn matches(self, achievement: &Achievement) -> bool {
        match self {
            Filter::All => true,
            Filter::Unlocked => achievement.unlocked,
            Filter::Locked => !achievement.unlocked,
        }
    }
}

pub struct State {
    snapshots: HashMap<AppId, AchievementsSnapshot>,
    pub filter: Filter,
    /// The achievement whose change is on its way to Steam.
    pub saving: Option<(AppId, String)>,
    art: ArtCache,
}

impl State {
    pub fn new() -> Self {
        Self {
            snapshots: HashMap::new(),
            filter: Filter::All,
            saving: None,
            art: ArtCache::new(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Store a snapshot from the backend.
    pub fn apply(&mut self, snapshot: AchievementsSnapshot) {
        self.snapshots.insert(snapshot.app_id, snapshot);
    }

    pub fn get(&self, app_id: AppId) -> Option<&AchievementsSnapshot> {
        self.snapshots.get(&app_id)
    }

    pub fn is_saving(&self, app_id: AppId, internal_name: &str) -> bool {
        matches!(&self.saving, Some((saving_app, saving_name)) if *saving_app == app_id && saving_name == internal_name)
    }

    pub fn clear_saving(&mut self, app_id: AppId, internal_name: &str) {
        if self.is_saving(app_id, internal_name) {
            self.saving = None;
        }
    }

    /// True while a save is on its way (keeps the spinner animating).
    pub fn any_saving(&self) -> bool {
        self.saving.is_some()
    }

    fn art(&self) -> &ArtCache {
        &self.art
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

// -- library: most recent achievements ---------------------------------------

/// The "most recent achievements" card under the app info. Hidden while
/// loading, when Steam has no achievements for the game, or when the read
/// failed (the settings tab shows the error).
pub fn recent_view<'a>(state: &'a State, app_id: AppId, tokens: Tokens) -> Option<Element<'a, Message>> {
    let snapshot = state.get(app_id)?;
    if snapshot.loading && snapshot.achievements.is_empty() {
        return None;
    }
    if snapshot.error.is_some() || snapshot.achievements.is_empty() {
        return None;
    }
    let total = snapshot.total();
    let unlocked = snapshot.unlocked();
    let fraction = if total == 0 { 0.0 } else { unlocked as f32 / total as f32 };

    let mut children: Vec<Element<'a, Message>> = Vec::new();
    children.push(
        row![
            icon(icons::TROPHY, 18.0, move |_| tokens.primary()),
            text("Achievements")
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            theme::space(Length::Fill, Length::Shrink),
            text(format!("{unlocked} of {total} unlocked"))
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );
    children.push(
        progress_bar(0.0..=1.0, fraction)
            .girth(Length::Fixed(6.0))
            .length(Length::Fill)
            .style(theme::progress_style(tokens))
            .into(),
    );

    let recent = snapshot.recent(3);
    if recent.is_empty() {
        children.push(
            text("No achievements unlocked yet.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    } else {
        for achievement in recent {
            children.push(recent_row(state, achievement, tokens));
        }
    }

    let view_all_ink = tokens.primary();
    let view_all = AnimatedButton::new(
        row![
            text("View all").size(12).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
            icon(icons::CHEVRON_RIGHT, 14.0, move |_| view_all_ink),
        ]
        .spacing(2)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(5.0, 8.0, 5.0, 12.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenAll(app_id))
    .style(theme::button_style::text(tokens));
    children.push(
        row![theme::space(Length::Fill, Length::Shrink), view_all]
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into(),
    );

    Some(
        container(column(children).spacing(10).width(Length::Fill))
            .width(Length::Fill)
            .padding(theme::padding4(14.0, 16.0, 10.0, 16.0))
            .style(theme::surface::row)
            .into(),
    )
}

fn recent_row<'a>(state: &'a State, achievement: &Achievement, tokens: Tokens) -> Element<'a, Message> {
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    lines.push(
        text(achievement.name.clone())
            .size(13)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .width(Length::Fill)
            .into(),
    );
    if !achievement.description.is_empty() {
        lines.push(
            text(achievement.description.clone())
                .size(11)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    let when = if achievement.unlock_time > 0 {
        format!("Unlocked {}", fmt_date(achievement.unlock_time))
    } else {
        "Unlocked".to_string()
    };
    lines.push(
        text(when)
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into(),
    );
    row![
        ach_icon(state, achievement, true, 38.0, tokens),
        column(lines).spacing(2).width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

// -- per-game settings tab ---------------------------------------------------

/// The Achievements tab of the per-game settings. Unlock and Lock buttons
/// are only shown while Developer mode is on; changing an achievement
/// writes to the real Steam account.
pub fn view<'a>(state: &'a State, game: &Game, developer_mode: bool, tokens: Tokens) -> Element<'a, Message> {
    let app_id = game.app_id;
    let snapshot = state.get(app_id);

    let loading = snapshot.map(|snapshot| snapshot.loading).unwrap_or(true);
    let total = snapshot.map(AchievementsSnapshot::total).unwrap_or(0);
    let unlocked = snapshot.map(AchievementsSnapshot::unlocked).unwrap_or(0);

    let refresh_ink = if loading { theme::OUTLINE } else { tokens.primary() };
    let refresh = AnimatedButton::new(icon(icons::SYNC, 16.0, move |_| refresh_ink))
        .padding(theme::padding4(7.0, 8.0, 7.0, 8.0))
        .clip_radius(theme::PILL)
        .on_press_maybe((!loading).then_some(Message::Refresh(app_id)))
        .disabled(loading)
        .style(theme::button_style::tonal(tokens));

    let mut head_children: Vec<Element<'a, Message>> = vec![
        icon(icons::TROPHY, 18.0, move |_| tokens.primary()).into(),
        text("Achievements")
            .size(15)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .into(),
        theme::space(Length::Fill, Length::Shrink).into(),
    ];
    if total > 0 {
        head_children.push(
            text(format!("{unlocked} of {total} unlocked"))
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    head_children.push(refresh.into());
    let head = row(head_children)
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    let Some(snapshot) = snapshot else {
        return column![head, muted_banner("Loading achievements from Steam…")]
            .spacing(10)
            .width(Length::Fill)
            .into();
    };

    let mut content: Vec<Element<'a, Message>> = vec![head.into()];
    if let Some(error) = &snapshot.error {
        content.push(error_banner(error));
    }
    if snapshot.loading && snapshot.achievements.is_empty() {
        content.push(muted_banner("Loading achievements from Steam…"));
        return column(content).spacing(10).width(Length::Fill).into();
    }
    if snapshot.achievements.is_empty() {
        content.push(muted_banner("This game has no achievements."));
        return column(content).spacing(10).width(Length::Fill).into();
    }

    // Progress: a slim linear bar with the percentage.
    let total = snapshot.total();
    let unlocked = snapshot.unlocked();
    let fraction = if total == 0 { 0.0 } else { unlocked as f32 / total as f32 };
    let percent = (fraction * 100.0).round() as u32;
    let pct_color = tokens.primary();
    content.push(
        column![
            progress_bar(0.0..=1.0, fraction)
                .girth(Length::Fixed(6.0))
                .length(Length::Fill)
                .style(theme::progress_style(tokens)),
            text(format!("{percent}% complete"))
                .size(11)
                .style(move |t: &Theme| iced::widget::text::Style {
                    color: Some(if percent > 0 { pct_color } else { theme::color::muted(t) })
                }),
        ]
        .spacing(5)
        .width(Length::Fill)
        .into(),
    );

    // Filter chips with counts.
    let chips: Vec<Element<'a, Message>> = Filter::ALL
        .iter()
        .map(|&filter| {
            let count = match filter {
                Filter::All => total,
                Filter::Unlocked => unlocked,
                Filter::Locked => total - unlocked,
            };
            let selected = state.filter == filter;
            AnimatedButton::new(
                text(format!("{} {count}", filter.label()))
                    .size(12)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            )
            .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
            .clip_radius(theme::PILL)
            .on_press(Message::FilterChanged(filter))
            .style(theme::button_style::filter_chip(selected, tokens))
            .into()
        })
        .collect();
    content.push(row(chips).spacing(6).align_y(Alignment::Center).into());

    // The achievements that pass the filter, in the game's own order.
    let visible: Vec<&Achievement> = snapshot
        .achievements
        .iter()
        .filter(|achievement| state.filter.matches(achievement))
        .collect();
    if visible.is_empty() {
        let message = match state.filter {
            Filter::Unlocked => "No achievements unlocked yet.",
            Filter::Locked => "Every achievement is unlocked.",
            Filter::All => "This game has no achievements.",
        };
        content.push(muted_banner(message));
    } else {
        let rows: Vec<Element<'a, Message>> = visible
            .into_iter()
            .map(|achievement| achievement_row(state, app_id, achievement, developer_mode, tokens))
            .collect();
        content.push(column(rows).spacing(8).width(Length::Fill).into());
    }

    let note = if developer_mode {
        "Developer mode is on. A change is saved to Steam right away and changes your real achievement data. You must confirm each change."
    } else {
        "Developer mode is off. You can read achievements here. Turn on Developer mode in Settings to unlock or lock them."
    };
    content.push(
        text(note)
            .size(11)
            .style(move |t: &Theme| iced::widget::text::Style {
                color: Some(if developer_mode { theme::WARNING } else { theme::color::muted(t) })
            })
            .into(),
    );

    column(content).spacing(10).width(Length::Fill).into()
}

fn achievement_row<'a>(
    state: &'a State,
    app_id: AppId,
    achievement: &Achievement,
    developer_mode: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    let saving = state.is_saving(app_id, &achievement.internal_name);
    let unlocked = achievement.unlocked;

    // Icon and texts.
    let name_color = if unlocked { theme::ON_SURFACE } else { theme::ON_SURFACE_VARIANT };
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    let mut title: Vec<Element<'a, Message>> = vec![
        text(achievement.name.clone())
            .size(13)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(name_color) })
            .into(),
    ];
    if achievement.archived {
        title.push(chip("Archived", theme::Role::Neutral, tokens));
    }
    lines.push(row(title).spacing(8).align_y(Alignment::Center).width(Length::Fill).into());
    if !achievement.description.is_empty() {
        lines.push(
            text(achievement.description.clone())
                .size(11)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    let mut meta = if unlocked {
        if achievement.unlock_time > 0 {
            format!("Unlocked {}", fmt_date(achievement.unlock_time))
        } else {
            "Unlocked".to_string()
        }
    } else {
        "Locked".to_string()
    };
    // A hidden, locked achievement keeps its content secret, so it does not
    // show how many players unlocked it either.
    if !(achievement.hidden && !unlocked) {
        if let Some(percent) = achievement.global_percent {
            meta.push_str(&format!(" · {} of players", fmt_percent(percent)));
        }
    }
    lines.push(
        text(meta)
            .size(11)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into(),
    );

    // Action: unlock, lock, or a spinner while Steam is saving the change.
    let action: Element<'a, Message> = if saving {
        let ink = tokens.on_secondary_container();
        AnimatedButton::new(
            row![
                Spinner::new(14.0, ink).track_visible(false).thickness(2.0).view(),
                text("Saving…").size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .disabled(true)
        .style(theme::button_style::tonal(tokens))
        .into()
    } else if achievement.archived && !unlocked {
        chip("Unavailable", theme::Role::Neutral, tokens)
    } else if !developer_mode {
        // Read-only: no Lock/Unlock buttons unless Developer mode is on.
        theme::space(Length::Shrink, Length::Shrink).into()
    } else if unlocked {
        AnimatedButton::new(
            text("Lock").size(12).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
        )
        .padding(theme::padding4(6.0, 14.0, 6.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(Message::Toggle {
            app_id,
            internal_name: achievement.internal_name.clone(),
            unlocked: false,
        })
        .style(theme::button_style::tonal(tokens))
        .into()
    } else {
        AnimatedButton::new(
            text("Unlock").size(12).font(iced::Font {
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            }),
        )
        .padding(theme::padding4(6.0, 14.0, 6.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(Message::Toggle {
            app_id,
            internal_name: achievement.internal_name.clone(),
            unlocked: true,
        })
        .style(theme::button_style::filled(tokens))
        .into()
    };

    container(
        row![
            ach_icon(state, achievement, unlocked, 44.0, tokens),
            column(lines).spacing(3).width(Length::Fill),
            action,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::SURFACE_LOW)),
        text_color: Some(theme::ON_SURFACE),
        border: Border { radius: 12.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

/// Achievement icon: the cached Steam image when there is one, else a
/// trophy badge in the accent color (unlocked) or muted (locked).
fn ach_icon<'a>(
    state: &'a State,
    achievement: &Achievement,
    unlocked: bool,
    size: f32,
    tokens: Tokens,
) -> Element<'a, Message> {
    let path = if unlocked {
        achievement.icon_path.as_deref().or(achievement.icon_gray_path.as_deref())
    } else {
        achievement.icon_gray_path.as_deref().or(achievement.icon_path.as_deref())
    };
    if let Some(path) = path {
        return image(state.art().file(path))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(size * 0.22)
            .into();
    }
    let (bg, fg) = if unlocked {
        (theme::with_alpha(tokens.primary(), 0.16), tokens.primary())
    } else {
        (theme::SURFACE_HIGH, theme::OUTLINE)
    };
    container(icon(icons::TROPHY, size * 0.5, move |_| fg))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: (size * 0.22).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn chip<'a>(label: &'static str, role: theme::Role, tokens: Tokens) -> Element<'a, Message> {
    let style = theme::chip_style(role, tokens);
    container(text(label).size(10).font(iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }))
    .height(Length::Fixed(20.0))
    .padding([0, 7])
    .align_y(Alignment::Center)
    .style(move |t: &Theme| style(t))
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

fn error_banner<'a>(message: &str) -> Element<'a, Message> {
    container(
        row![
            icon(icons::WARNING, 15.0, |_| theme::ERROR),
            text(message.to_string())
                .size(12)
                .wrapping(Wrapping::WordOrGlyph)
                .style(|_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::ON_ERROR_CONTAINER)
                })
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

/// "42%" or "3.5%" depending on the value.
fn fmt_percent(value: f32) -> String {
    if value >= 10.0 || value.fract() == 0.0 {
        format!("{:.0}%", value)
    } else {
        format!("{:.1}%", value)
    }
}

/// "24 Dec 2026" for a Unix time (UTC, like the cloud save times).
fn fmt_date(ts: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let secs = ts as i64;
    let days = secs.div_euclid(86_400);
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
    format!("{day} {} {year}", MONTHS[(month - 1).clamp(0, 11) as usize])
}
