//! Friends & chat screen: the friend list on the left (avatar with a
//! presence dot, name, what they are doing, unread badge) and the open
//! conversation on the right with speech bubbles and a message box.

use std::collections::HashMap;

use iced::widget::{column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use crate::data::model::{ChatMessage, Friend, FriendPresence, FriendsSnapshot};
use crate::icons::{self, icon};
use crate::theme::{self, Tokens};
use crate::widgets::avatar::{self, Presence};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;

/// How the friend list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendSort {
    Status,
    Name,
    LastSeen,
}

impl FriendSort {
    pub const ALL: [FriendSort; 3] = [FriendSort::Status, FriendSort::Name, FriendSort::LastSeen];

    pub fn label(self) -> &'static str {
        match self {
            FriendSort::Status => "Online first",
            FriendSort::Name => "Name",
            FriendSort::LastSeen => "Last seen",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    /// A friend was clicked in the list.
    FriendSelected(u64),
    /// The text in the message box changed.
    DraftChanged(String),
    /// The message box was submitted (Enter or the send button).
    Send,
    /// The sort order of the friend list changed.
    SortChanged(FriendSort),
    /// The sort menu button was clicked.
    ToggleSortMenu,
}

/// State of the Friends screen while the app runs.
pub struct State {
    pub snapshot: FriendsSnapshot,
    /// SteamID64 of the friend whose conversation is shown.
    pub selected: Option<u64>,
    /// Text in the message box.
    pub draft: String,
    sort: FriendSort,
    sort_open: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            snapshot: FriendsSnapshot::default(),
            selected: None,
            draft: String::new(),
            sort: FriendSort::Status,
            sort_open: false,
        }
    }

    pub fn set_sort(&mut self, sort: FriendSort) {
        self.sort = sort;
        self.sort_open = false;
    }

    pub fn toggle_sort_menu(&mut self) {
        self.sort_open = !self.sort_open;
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Apply a fresh snapshot from the backend.
    pub fn apply(&mut self, snapshot: FriendsSnapshot) {
        if let Some(id) = self.selected {
            let still_there = snapshot.friends.iter().any(|friend| friend.steam_id == id)
                || snapshot.open_friend == id
                || snapshot.threads.iter().any(|thread| thread.friend_id == id);
            if !still_there {
                self.selected = None;
                self.draft.clear();
            }
        }
        if self.selected.is_none() && snapshot.open_friend != 0 {
            self.selected = Some(snapshot.open_friend);
        }
        self.snapshot = snapshot;
    }

    /// Pick a friend: opens the conversation (the app sends `ChatOpen`).
    pub fn select(&mut self, friend_id: u64) {
        if self.selected != Some(friend_id) {
            self.draft.clear();
        }
        self.selected = Some(friend_id);
    }

    pub fn selected_friend(&self) -> Option<&Friend> {
        self.selected
            .and_then(|id| self.snapshot.friends.iter().find(|friend| friend.steam_id == id))
    }

    /// The open conversation's messages, if any were loaded.
    pub fn messages(&self) -> &[ChatMessage] {
        let Some(id) = self.selected else {
            return &[];
        };
        self.snapshot
            .threads
            .iter()
            .find(|thread| thread.friend_id == id)
            .map(|thread| thread.messages.as_slice())
            .unwrap_or(&[])
    }

    /// True while any friend is typing (keeps the typing text ticking).
    pub fn any_typing(&self) -> bool {
        let now = unix_now();
        self.snapshot.typing.iter().any(|entry| entry.until_unix > now)
    }

    pub fn thread_loaded(&self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        self.snapshot
            .threads
            .iter()
            .find(|thread| thread.friend_id == id)
            .map(|thread| thread.loaded)
            .unwrap_or(false)
    }

    /// Take the trimmed draft text for the selected friend, if it is not empty.
    pub fn take_draft(&mut self) -> Option<(u64, String)> {
        let id = self.selected?;
        let text = self.draft.trim().to_string();
        if text.is_empty() {
            return None;
        }
        self.draft.clear();
        Some((id, text))
    }

    /// Unread count for each friend: loaded threads first, then the active
    /// session counts for conversations that were never opened.
    fn unread_map(&self) -> HashMap<u64, u32> {
        let mut map = HashMap::new();
        for thread in &self.snapshot.threads {
            if thread.unread > 0 {
                map.insert(thread.friend_id, thread.unread);
            }
        }
        map
    }
}

fn presence_of(presence: FriendPresence) -> Presence {
    match presence {
        FriendPresence::Offline => Presence::Offline,
        FriendPresence::Online | FriendPresence::LookingToTrade | FriendPresence::LookingToPlay => Presence::Online,
        FriendPresence::Busy => Presence::DoNotDisturb,
        FriendPresence::Away | FriendPresence::Snooze => Presence::Away,
    }
}

/// What a friend is doing now, and the color of that line.
fn activity(friend: &Friend) -> (String, iced::Color) {
    if friend.presence.is_online() && !friend.game_name.is_empty() {
        (format!("In game: {}", friend.game_name), theme::SUCCESS)
    } else if friend.presence.is_online() {
        (friend.presence.label().to_string(), theme::ON_SURFACE_VARIANT)
    } else {
        (FriendPresence::Offline.label().to_string(), theme::OUTLINE)
    }
}

/// Current Unix time in seconds.
fn unix_now() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

/// True when this friend is typing right now.
fn typing_active(state: &State, friend_id: u64, now: u32) -> bool {
    state
        .snapshot
        .typing
        .iter()
        .any(|entry| entry.friend_id == friend_id && entry.until_unix > now)
}

/// Time of a message: "14:32" for today, "2026-12-22 14:32" for older
/// messages. Times are UTC, the same clock Steam sends.
fn fmt_clock(timestamp: u32, now: u32) -> String {
    if timestamp == 0 {
        return String::new();
    }
    let secs = timestamp % 86_400;
    let clock = format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60);
    if timestamp / 86_400 == now / 86_400 {
        return clock;
    }
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = (timestamp / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02} {clock}")
}

pub fn view<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let list = friend_list(state, tokens);
    let chat = chat_pane(state, tokens);
    row![list, chat].width(Length::Fill).height(Length::Fill).into()
}

/// The friend list in the chosen order.
fn ordered_friends(state: &State) -> Vec<&Friend> {
    let mut friends: Vec<&Friend> = state.snapshot.friends.iter().collect();
    let by_name = |a: &&Friend, b: &&Friend| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.steam_id.cmp(&b.steam_id))
    };
    match state.sort {
        // The backend already sends online friends first, then by name.
        FriendSort::Status => {}
        FriendSort::Name => friends.sort_by(by_name),
        FriendSort::LastSeen => friends.sort_by(|a, b| {
            b.last_seen_unix
                .cmp(&a.last_seen_unix)
                .then_with(|| by_name(a, b))
        }),
    }
    friends
}

fn friend_list<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let online = state.snapshot.friends.iter().filter(|friend| friend.presence.is_online()).count();
    let total = state.snapshot.friends.len();
    let subtitle = if state.snapshot.loaded {
        format!("{online} online · {total} total")
    } else {
        "Loading your friends…".to_string()
    };
    let head = container(
        column![
            text("Friends")
                .size(22)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text(subtitle)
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

    // The sort options sit in a menu under a compact "Sort" button.
    let sort_chips: Vec<Element<'a, Message>> = FriendSort::ALL
        .iter()
        .map(|sort| {
            let selected = state.sort == *sort;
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
    let sort_button = AnimatedButton::new(text(format!("Sort: {}", state.sort.label())).size(12))
        .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
        .clip_radius(8.0)
        .on_press(Message::ToggleSortMenu)
        .style(theme::button_style::filter_chip(state.sort_open || state.sort != FriendSort::Status, tokens));
    let mut sort_controls: Vec<Element<'a, Message>> = vec![sort_button.into()];
    if state.sort_open {
        sort_controls.push(
            container(FlowRow::new(sort_chips, 6.0).line_spacing(6.0).width(Length::Fill))
                .width(Length::Fill)
                .padding(theme::padding4(8.0, 8.0, 8.0, 8.0))
                .style(theme::surface::low)
                .into(),
        );
    }
    let sort_bar = container(column(sort_controls).spacing(6).width(Length::Fill))
        .width(Length::Fill)
        .padding(theme::padding4(8.0, 10.0, 8.0, 10.0));

    let body: Element<'a, Message> = if !state.snapshot.loaded {
        empty_note("Loading friends…", "The list comes from your Steam account.")
    } else if total == 0 {
        empty_note("No friends yet", "Friends on your Steam account show up here.")
    } else {
        let unread = state.unread_map();
        let now = unix_now();
        let rows: Vec<Element<'a, Message>> = ordered_friends(state)
            .into_iter()
            .map(|friend| {
                let picked = state.selected == Some(friend.steam_id);
                let (activity, activity_color) = if typing_active(state, friend.steam_id, now) {
                    ("typing…".to_string(), tokens.primary())
                } else {
                    activity(friend)
                };
                let count = if picked { 0 } else { unread.get(&friend.steam_id).copied().unwrap_or(0) };
                let mut line: Vec<Element<'a, Message>> = vec![
                    avatar::avatar::<Message>(&friend.initial(), 36.0, presence_of(friend.presence), tokens),
                    column![
                        text(friend.name.clone())
                            .size(13)
                            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                        text(activity)
                            .size(11)
                            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(activity_color) }),
                    ]
                    .spacing(1)
                    .width(Length::Fill)
                    .into(),
                ];
                if count > 0 {
                    line.push(unread_badge(count, tokens));
                }
                AnimatedButton::new(row(line).spacing(10).align_y(Alignment::Center).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(7.0, 8.0, 7.0, 8.0))
                    .clip_radius(14.0)
                    .on_press(Message::FriendSelected(friend.steam_id))
                    .style(theme::button_style::plain_row(picked))
                    .into()
            })
            .collect();
        let list = scrollable(container(column(rows).spacing(2).width(Length::Fill)).padding(theme::padding4(6.0, 20.0, 12.0, 10.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrollable_style);
        container(list).width(Length::Fill).height(Length::Fill).into()
    };

    container(column![head, head_divider, sort_bar, body].height(Length::Fill).width(Length::Fill))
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

fn unread_badge<'a>(count: u32, tokens: Tokens) -> Element<'a, Message> {
    let label = if count > 99 { "99+".to_string() } else { count.to_string() };
    let fg = tokens.on_primary();
    container(text(label).size(11).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }).style(move |_t: &Theme| iced::widget::text::Style {
        color: Some(fg)
    }))
    .padding([1, 7])
    .style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(tokens.primary())),
        border: Border { radius: theme::PILL.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn empty_note<'a>(title: impl ToString, sub: impl ToString) -> Element<'a, Message> {
    container(
        column![
            text(title.to_string())
                .size(14)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text(sub.to_string())
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(4)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center(Length::Fill)
    .into()
}

fn chat_pane<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let Some(friend) = state.selected_friend() else {
        return container(
            column![
                icon(icons::FRIENDS, 42.0, |_| theme::OUTLINE),
                text("Pick a friend")
                    .size(16)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Open a conversation to read and send messages.")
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

    let now = unix_now();
    let (activity, activity_color) = if typing_active(state, friend.steam_id, now) {
        ("typing…".to_string(), tokens.primary())
    } else {
        activity(friend)
    };
    let header = container(
        row![
            avatar::avatar::<Message>(&friend.initial(), 40.0, presence_of(friend.presence), tokens),
            column![
                text(friend.name.clone())
                    .size(15)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text(activity)
                    .size(12)
                    .style(move |_t: &Theme| iced::widget::text::Style { color: Some(activity_color) }),
            ]
            .spacing(1)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(14.0, 20.0, 14.0, 20.0));

    let header_divider = container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider);

    let messages = state.messages();
    let history: Element<'a, Message> = if messages.is_empty() {
        let note = if state.thread_loaded() {
            format!("No messages yet. Say hi to {}.", friend.name)
        } else {
            "Loading messages…".to_string()
        };
        empty_note(note, "Messages come from Steam Chat.")
    } else {
        let rows: Vec<Element<'a, Message>> = messages
            .iter()
            .map(|message| bubble(message, now, tokens))
            .collect();
        let list = scrollable(container(column(rows).spacing(6).width(Length::Fill)).padding(theme::padding4(16.0, 28.0, 16.0, 20.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .anchor_bottom()
            .style(theme::scrollable_style);
        container(list).width(Length::Fill).height(Length::Fill).into()
    };

    let can_send = !state.draft.trim().is_empty();
    let input = text_input("Write a message…", &state.draft)
        .on_input(Message::DraftChanged)
        .on_submit(Message::Send)
        .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
        .size(14)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));
    let send_ink = tokens.on_primary();
    let send = AnimatedButton::new(icon(icons::SEND, 18.0, move |_| send_ink))
        .padding(theme::padding4(11.0, 13.0, 11.0, 13.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(can_send.then_some(Message::Send))
        .disabled(!can_send)
        .style(theme::button_style::filled(tokens));
    let composer = container(row![input, send].spacing(8).align_y(Alignment::Center).width(Length::Fill))
        .width(Length::Fill)
        .padding(theme::padding4(12.0, 20.0, 16.0, 20.0));

    column![header, header_divider, history, composer]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn bubble<'a>(message: &ChatMessage, now: u32, tokens: Tokens) -> Element<'a, Message> {
    let mine = message.from_me;
    let bg = if mine { tokens.primary_container() } else { theme::SURFACE_HIGH };
    let fg = if mine { tokens.on_primary_container() } else { theme::ON_SURFACE };
    let body = column![
        text(message.text.clone()).size(14).style(move |_t: &Theme| iced::widget::text::Style {
            color: Some(fg)
        }),
    ]
    .spacing(2);
    let clock = fmt_clock(message.timestamp, now);
    let bubble = container(
        column![
            body,
            text(clock)
                .size(10)
                .style(move |_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::with_alpha(fg, 0.65))
                }),
        ]
        .spacing(2),
    )
    .padding(theme::padding4(8.0, 12.0, 7.0, 12.0))
    .max_width(520.0)
    .style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            radius: if mine {
                iced::border::Radius { top_left: 16.0, bottom_left: 16.0, top_right: 16.0, bottom_right: 4.0 }
            } else {
                iced::border::Radius { top_left: 16.0, bottom_left: 4.0, top_right: 16.0, bottom_right: 16.0 }
            },
            ..Border::default()
        },
        ..container::Style::default()
    });

    if mine {
        row![theme::space(Length::Fill, Length::Shrink), bubble]
            .width(Length::Fill)
            .spacing(0)
            .into()
    } else {
        row![bubble, theme::space(Length::Fill, Length::Shrink)]
            .width(Length::Fill)
            .spacing(0)
            .into()
    }
}
