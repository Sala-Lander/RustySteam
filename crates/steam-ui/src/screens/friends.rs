//! Friends & chat screen: the friend list on the left (avatar with a
//! presence dot, name, what they are doing, unread badge) and the open
//! conversation on the right with speech bubbles and a message box.

use std::collections::HashMap;

use iced::widget::{column, container, image, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, ContentFit, Element, Length, Theme};

use crate::data::model::{ChatMessage, Friend, FriendPresence, FriendProfile, FriendsSnapshot, GroupChat};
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

/// Which list is shown on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendsTab {
    Friends,
    Groups,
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
    /// Switch between the friend list and the group chats.
    TabSelected(FriendsTab),
    /// Load the Steam profile of a friend.
    LoadProfile(u64),
    /// Close the profile panel.
    CloseProfile,
    /// Block or unblock a friend on Steam.
    Block(u64, bool),
    /// A group chat was clicked in the list.
    GroupSelected(u64),
    /// Text in the group chat message box changed.
    GroupDraftChanged(String),
    /// Send the group chat message.
    GroupSend,
    /// Open or close the form that makes a new group chat.
    GroupCreateToggle,
    GroupCreateName(String),
    GroupCreateFriend(u64),
    GroupCreateSubmit,
    /// Leave a group chat.
    GroupLeave(u64),
    /// Open the friend picker to invite someone into the open group.
    GroupInviteToggle,
    /// Invite this friend into the open group.
    GroupInvite(u64),
    /// Refresh the group chat list.
    GroupReload,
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
    pub tab: FriendsTab,
    /// The profile loaded for a friend.
    pub profile: Option<FriendProfile>,
    pub profile_for: Option<u64>,
    pub profile_loading: bool,
    /// Loaded avatar image of the profile: path on disk.
    pub avatar_path: Option<(String, String)>,
    /// Text in the group chat message box.
    pub group_draft: String,
    /// New group chat form.
    pub group_create_open: bool,
    pub group_create_name: String,
    pub group_create_friends: Vec<u64>,
    /// Friend picker of the open group.
    pub group_invite_open: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            snapshot: FriendsSnapshot::default(),
            selected: None,
            draft: String::new(),
            sort: FriendSort::Status,
            sort_open: false,
            tab: FriendsTab::Friends,
            profile: None,
            profile_for: None,
            profile_loading: false,
            avatar_path: None,
            group_draft: String::new(),
            group_create_open: false,
            group_create_name: String::new(),
            group_create_friends: Vec::new(),
            group_invite_open: false,
        }
    }

    /// A profile arrived from the backend.
    pub fn apply_profile(&mut self, profile: FriendProfile) {
        self.profile_for = Some(profile.friend_id);
        self.profile_loading = false;
        self.avatar_path = None;
        self.profile = Some(profile);
    }

    /// A downloaded image arrived; keep it when it is the profile avatar.
    pub fn on_image(&mut self, url: &str, path: Option<&str>) {
        if let (Some(profile), Some(path)) = (&self.profile, path) {
            if profile.avatar_url == url {
                self.avatar_path = Some((url.to_string(), path.to_string()));
            }
        }
    }

    /// The open group chat, when there is one.
    pub fn open_group(&self) -> Option<&GroupChat> {
        if self.snapshot.open_group == 0 {
            return None;
        }
        self.snapshot.groups.iter().find(|group| group.id == self.snapshot.open_group)
    }

    /// Take the trimmed group draft, when it is not empty.
    pub fn take_group_draft(&mut self) -> Option<(u64, String)> {
        let group_id = self.snapshot.open_group;
        if group_id == 0 {
            return None;
        }
        let text = self.group_draft.trim().to_string();
        if text.is_empty() {
            return None;
        }
        self.group_draft.clear();
        Some((group_id, text))
    }

    /// True when this friend is blocked.
    pub fn is_blocked(&self, friend_id: u64) -> bool {
        self.snapshot.blocked.iter().any(|blocked| blocked.steam_id == friend_id)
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

    /// Switch between the friend list and the group chats.
    pub fn select_tab(&mut self, tab: FriendsTab) {
        self.tab = tab;
        self.profile = None;
        self.profile_for = None;
        self.profile_loading = false;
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

pub fn view<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    match state.tab {
        FriendsTab::Friends => {
            let list = friend_list(state, tokens);
            let chat = chat_pane(state, tokens);
            row![list, chat].width(Length::Fill).height(Length::Fill).into()
        }
        FriendsTab::Groups => {
            let list = group_list(state, tokens);
            let chat = group_pane(state, tokens);
            row![list, chat].width(Length::Fill).height(Length::Fill).into()
        }
    }
}

/// The two tabs of the left column: friends and group chats.
fn tab_bar<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let mut chips: Vec<Element<'a, Message>> = Vec::new();
    for (tab, label) in [
        (FriendsTab::Friends, format!("Friends ({})", state.snapshot.friends.len())),
        (FriendsTab::Groups, format!("Group chats ({})", state.snapshot.groups.len())),
    ] {
        let active = state.tab == tab;
        chips.push(
            AnimatedButton::new(
                text(label)
                    .size(12)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            )
            .padding(theme::padding4(6.0, 10.0, 6.0, 10.0))
            .clip_radius(8.0)
            .on_press(Message::TabSelected(tab))
            .style(theme::button_style::filter_chip(active, tokens))
            .into(),
        );
    }
    container(row(chips).spacing(6).align_y(Alignment::Center))
        .width(Length::Fill)
        .padding(theme::padding4(0.0, 14.0, 10.0, 14.0))
        .into()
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
    } else if total == 0 && state.snapshot.blocked.is_empty() {
        empty_note("No friends yet", "Friends on your Steam account show up here.")
    } else {
        let unread = state.unread_map();
        let now = unix_now();
        let mut rows: Vec<Element<'a, Message>> = ordered_friends(state)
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
        if !state.snapshot.blocked.is_empty() {
            rows.push(
                container(
                    text("Blocked")
                        .size(12)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                )
                .padding(theme::padding4(10.0, 8.0, 4.0, 8.0))
                .into(),
            );
            for blocked in &state.snapshot.blocked {
                let initial = blocked
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "?".to_string());
                let unblock = AnimatedButton::new(text("Unblock").size(12))
                    .padding(theme::padding4(5.0, 10.0, 5.0, 10.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::Block(blocked.steam_id, false))
                    .style(theme::button_style::tonal(tokens));
                rows.push(
                    row![
                        avatar::avatar::<Message>(&initial, 30.0, Presence::Offline, tokens),
                        column![
                            text(blocked.name.clone()).size(13),
                            text("Blocked on Steam")
                                .size(11)
                                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        unblock,
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .width(Length::Fill)
                    .into(),
                );
            }
        }
        let list = scrollable(container(column(rows).spacing(2).width(Length::Fill)).padding(theme::padding4(6.0, 20.0, 12.0, 10.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrollable_style);
        // Keep the chat readable on a maximized window: the messages and the
        // composer sit in a centered column instead of running edge to edge.
        container(container(list).width(Length::Fill).max_width(1000.0).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    };

    container(column![head, tab_bar(state, tokens), head_divider, sort_bar, body].height(Length::Fill).width(Length::Fill))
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

fn chat_pane<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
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
    let mut name_col: Vec<Element<'a, Message>> = vec![
        text(friend.name.clone())
            .size(15)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .into(),
        text(activity)
            .size(12)
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(activity_color) })
            .into(),
    ];
    if friend.presence.is_online() && !friend.game_name.is_empty() {
        for (key, value) in friend.rich_presence.iter().take(4) {
            name_col.push(
                text(format!("{key}: {value}"))
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .into(),
            );
        }
        if !friend.server.is_empty() {
            name_col.push(
                text(format!("Server: {}", friend.server))
                    .size(11)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .into(),
            );
        }
    }
    let profile_open = state.profile_for == Some(friend.steam_id);
    let profile_btn = AnimatedButton::new(
        text(if profile_open { "Hide profile" } else { "Profile" }).size(12),
    )
    .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
    .clip_radius(theme::PILL)
    .on_press(if profile_open {
        Message::CloseProfile
    } else {
        Message::LoadProfile(friend.steam_id)
    })
    .style(theme::button_style::tonal(tokens));
    let blocked = state.is_blocked(friend.steam_id);
    let block_btn = AnimatedButton::new(text(if blocked { "Unblock" } else { "Block" }).size(12))
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press(Message::Block(friend.steam_id, !blocked))
        .style(theme::button_style::tonal(tokens));
    let header = container(
        row![
            avatar::avatar::<Message>(&friend.initial(), 40.0, presence_of(friend.presence), tokens),
            column(name_col).spacing(1).width(Length::Fill),
            row![profile_btn, block_btn].spacing(6).align_y(Alignment::Center),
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
    let profile_el: Option<Element<'a, Message>> = if state.profile_for == Some(friend.steam_id) {
        Some(match &state.profile {
            Some(profile) if profile.friend_id == friend.steam_id => {
                profile_panel(profile, state.avatar_path.as_ref(), tokens)
            }
            None if state.profile_loading => container(text("Loading the Steam profile…").size(12))
                .width(Length::Fill)
                .padding(theme::padding4(12.0, 20.0, 12.0, 20.0))
                .into(),
            _ => container(text("The profile could not be loaded. Press Profile to try again.").size(12))
                .width(Length::Fill)
                .padding(theme::padding4(12.0, 20.0, 12.0, 20.0))
                .into(),
        })
    } else {
        None
    };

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
        // Keep the chat readable on a maximized window: the messages and the
        // composer sit in a centered column instead of running edge to edge.
        container(container(list).width(Length::Fill).max_width(1000.0).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .into()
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

    let mut pane: Vec<Element<'a, Message>> = vec![header.into(), header_divider.into()];
    if let Some(profile) = profile_el {
        pane.push(profile);
    }
    pane.push(history);
    pane.push(
        container(container(composer).width(Length::Fill).max_width(1000.0))
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into(),
    );
    column(pane).width(Length::Fill).height(Length::Fill).into()
}

/// The Steam profile card of a friend: avatar, status and top games.
fn profile_panel<'a>(
    profile: &'a FriendProfile,
    avatar_path: Option<&(String, String)>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if let Some(error) = &profile.error {
        children.push(
            text(error.clone())
                .size(12)
                .style(|_t: &Theme| iced::widget::text::Style { color: Some(theme::ERROR) })
                .into(),
        );
    }
    let initial = profile
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());
    let avatar_el: Element<'a, Message> = match avatar_path {
        Some((url, path)) if url == &profile.avatar_url => image(iced::widget::image::Handle::from_path(path))
            .width(Length::Fixed(64.0))
            .height(Length::Fixed(64.0))
            .content_fit(ContentFit::Cover)
            .border_radius(32.0)
            .into(),
        _ => avatar::avatar::<Message>(&initial, 64.0, Presence::Online, tokens),
    };
    let mut facts: Vec<String> = Vec::new();
    if !profile.online_state.is_empty() {
        facts.push(profile.online_state.clone());
    }
    if !profile.privacy.is_empty() {
        facts.push(format!("Profile: {}", profile.privacy));
    }
    if !profile.member_since.is_empty() {
        facts.push(format!("Member since {}", profile.member_since));
    }
    if !profile.location.is_empty() {
        facts.push(profile.location.clone());
    }
    let mut info: Vec<Element<'a, Message>> = vec![
        text(profile.name.clone())
            .size(16)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .into(),
    ];
    if !profile.status_message.is_empty() {
        info.push(
            text(format!("\u{201c}{}\u{201d}", profile.status_message))
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    if !facts.is_empty() {
        info.push(
            text(facts.join(" · "))
                .size(11)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    let total_hours = profile.total_minutes as f64 / 60.0;
    info.push(
        text(format!("{} games · {:.1} hours in total", profile.game_count, total_hours))
            .size(12)
            .into(),
    );
    if !profile.note.is_empty() {
        info.push(
            text(profile.note.clone())
                .size(11)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    }
    children.push(
        row![
            avatar_el,
            column(info).spacing(3).width(Length::Fill),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into(),
    );
    if !profile.games.is_empty() {
        let mut games: Vec<Element<'a, Message>> = Vec::new();
        for game in profile.games.iter().take(8) {
            let hours = game.playtime_minutes as f64 / 60.0;
            games.push(
                row![
                    text(game.name.clone()).size(12).width(Length::Fill),
                    text(format!("{hours:.1} h"))
                        .size(12)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(10)
                .width(Length::Fill)
                .into(),
            );
        }
        children.push(
            column![
                text("Most played games")
                    .size(12)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                column(games).spacing(3).width(Length::Fill),
            ]
            .spacing(6)
            .width(Length::Fill)
            .into(),
        );
    }
    container(column(children).spacing(12).width(Length::Fill))
        .width(Length::Fill)
        .padding(theme::padding4(12.0, 20.0, 14.0, 20.0))
        .style(theme::surface::low)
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

fn small_button<'a>(label: &str, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label.to_string()).size(12))
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(theme::button_style::tonal(tokens))
        .into()
}

/// The left column of the group chat tab.
fn group_list<'a>(state: &State, tokens: Tokens) -> Element<'a, Message> {
    let unread_groups = state
        .snapshot
        .groups
        .iter()
        .filter(|group| group.unread > 0)
        .count();
    let subtitle = if unread_groups > 0 {
        format!("{} group chats · {unread_groups} with unread messages", state.snapshot.groups.len())
    } else {
        format!("{} group chats", state.snapshot.groups.len())
    };
    let head = container(
        column![
            text("Group chats")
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
    let controls = container(
        row![
            small_button("New group", Message::GroupCreateToggle, tokens),
            small_button("Refresh", Message::GroupReload, tokens),
        ]
        .spacing(6),
    )
    .width(Length::Fill)
    .padding(theme::padding4(0.0, 14.0, 10.0, 14.0));
    let divider = container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider);
    let body: Element<'a, Message> = if state.snapshot.groups.is_empty() {
        empty_note("No group chats", "Make a group chat with your Steam friends.")
    } else {
        let mut rows: Vec<Element<'a, Message>> = Vec::new();
        for group in &state.snapshot.groups {
            let picked = state.snapshot.open_group == group.id;
            let online = group.members.iter().filter(|m| m.presence.is_online()).count();
            let mut line: Vec<Element<'a, Message>> = vec![
                column![
                    text(group.name.clone())
                        .size(13)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    text(format!("{} members · {online} online", group.members.len()))
                        .size(11)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(1)
                .width(Length::Fill)
                .into(),
            ];
            if !picked && group.unread > 0 {
                line.push(unread_badge(group.unread, tokens));
            }
            rows.push(
                AnimatedButton::new(row(line).spacing(10).align_y(Alignment::Center).width(Length::Fill))
                    .width(Length::Fill)
                    .padding(theme::padding4(7.0, 8.0, 7.0, 8.0))
                    .clip_radius(14.0)
                    .on_press(Message::GroupSelected(group.id))
                    .style(theme::button_style::plain_row(picked))
                    .into(),
            );
        }
        let list = scrollable(
            container(column(rows).spacing(2).width(Length::Fill))
                .padding(theme::padding4(6.0, 20.0, 12.0, 10.0)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::scrollable_style);
        // Keep the chat readable on a maximized window: the messages and the
        // composer sit in a centered column instead of running edge to edge.
        container(container(list).width(Length::Fill).max_width(1000.0).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    };
    container(column![head, controls, divider, body].height(Length::Fill).width(Length::Fill))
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

/// The right pane of the group chat tab.
fn group_pane<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    if state.group_create_open {
        return group_create_form(state, tokens);
    }
    let Some(group) = state.open_group() else {
        return container(
            column![
                icon(icons::FRIENDS, 42.0, |_| theme::OUTLINE),
                text("Pick a group chat")
                    .size(16)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Open a group chat or make a new one with your friends.")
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
    let online = group.members.iter().filter(|m| m.presence.is_online()).count();
    let header = container(
        row![
            column![
                text(group.name.clone())
                    .size(15)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text(format!("{} members · {online} online", group.members.len()))
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(1)
            .width(Length::Fill),
            row![
                small_button(
                    if state.group_invite_open { "Close" } else { "Invite" },
                    Message::GroupInviteToggle,
                    tokens
                ),
                small_button("Leave", Message::GroupLeave(group.id), tokens),
            ]
            .spacing(6),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(14.0, 20.0, 14.0, 20.0));
    let divider = container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider);

    let mut pane: Vec<Element<'a, Message>> = vec![header.into(), divider.into()];
    if state.group_invite_open {
        let member_ids: Vec<u64> = group.members.iter().map(|member| member.steam_id).collect();
        let candidates: Vec<Element<'a, Message>> = state
            .snapshot
            .friends
            .iter()
            .filter(|friend| !member_ids.contains(&friend.steam_id))
            .map(|friend| {
                AnimatedButton::new(text(friend.name.clone()).size(12))
                    .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
                    .clip_radius(theme::PILL)
                    .on_press(Message::GroupInvite(friend.steam_id))
                    .style(theme::button_style::tonal(tokens))
                    .into()
            })
            .collect();
        let picker: Element<'a, Message> = if candidates.is_empty() {
            text("All your friends are already in this group chat.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into()
        } else {
            FlowRow::new(candidates, 6.0).line_spacing(6.0).width(Length::Fill).into()
        };
        pane.push(
            container(picker)
                .width(Length::Fill)
                .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                .into(),
        );
    }

    let now = unix_now();
    let history: Element<'a, Message> = if group.messages.is_empty() {
        let note = if group.loaded {
            format!("No messages yet. Say hi to {}.", group.name)
        } else {
            "Loading messages…".to_string()
        };
        empty_note(note, "Messages come from Steam Chat.")
    } else {
        let rows: Vec<Element<'a, Message>> = group
            .messages
            .iter()
            .map(|message| group_bubble(message, now, tokens))
            .collect();
        let list = scrollable(
            container(column(rows).spacing(6).width(Length::Fill))
                .padding(theme::padding4(16.0, 28.0, 16.0, 20.0)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .anchor_bottom()
        .style(theme::scrollable_style);
        // Keep the chat readable on a maximized window: the messages and the
        // composer sit in a centered column instead of running edge to edge.
        container(container(list).width(Length::Fill).max_width(1000.0).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    };
    pane.push(history);

    let can_send = !state.group_draft.trim().is_empty();
    let input = text_input("Write a message…", &state.group_draft)
        .on_input(Message::GroupDraftChanged)
        .on_submit(Message::GroupSend)
        .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
        .size(14)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));
    let send_ink = tokens.on_primary();
    let send = AnimatedButton::new(icon(icons::SEND, 18.0, move |_| send_ink))
        .padding(theme::padding4(11.0, 13.0, 11.0, 13.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(can_send.then_some(Message::GroupSend))
        .disabled(!can_send)
        .style(theme::button_style::filled(tokens));
    pane.push(
        container(
            container(
                row![input, send]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .max_width(1000.0)
            .padding(theme::padding4(12.0, 20.0, 16.0, 20.0)),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .into(),
    );
    column(pane).width(Length::Fill).height(Length::Fill).into()
}

/// Form to make a new group chat and pick the friends to invite.
fn group_create_form<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Group chat name…", &state.group_create_name)
        .on_input(Message::GroupCreateName)
        .on_submit(Message::GroupCreateSubmit)
        .padding(theme::padding4(11.0, 14.0, 11.0, 14.0))
        .size(14)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));
    let friend_chips: Vec<Element<'a, Message>> = state
        .snapshot
        .friends
        .iter()
        .map(|friend| {
            let selected = state.group_create_friends.contains(&friend.steam_id);
            AnimatedButton::new(text(friend.name.clone()).size(12))
                .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
                .clip_radius(theme::PILL)
                .on_press(Message::GroupCreateFriend(friend.steam_id))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into()
        })
        .collect();
    let can_create = !state.group_create_name.trim().is_empty();
    let create = AnimatedButton::new(text("Create group chat").size(14).font(iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }))
    .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(can_create.then_some(Message::GroupCreateSubmit))
    .disabled(!can_create)
    .style(theme::button_style::filled(tokens));
    let cancel = small_button("Cancel", Message::GroupCreateToggle, tokens);
    let mut body: Vec<Element<'a, Message>> = vec![
        text("New group chat")
            .size(18)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .into(),
        text("Give the group a name and pick the friends to invite.")
            .size(12)
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
            .into(),
        input.into(),
    ];
    if friend_chips.is_empty() {
        body.push(
            text("No friends to invite yet.")
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                .into(),
        );
    } else {
        body.push(
            column![
                text(format!("Invite friends ({})", state.group_create_friends.len()))
                    .size(13)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                FlowRow::new(friend_chips, 6.0).line_spacing(6.0).width(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill)
            .into(),
        );
    }
    body.push(row![create, cancel].spacing(8).align_y(Alignment::Center).into());
    container(
        container(container(column(body).spacing(14).width(Length::Fill)).padding(22).style(theme::surface::card))
            .width(Length::Fill)
            .max_width(760.0)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 24.0, 28.0))
    .align_x(Alignment::Center)
    .into()
}

fn group_bubble<'a>(message: &crate::data::model::GroupChatMessage, now: u32, tokens: Tokens) -> Element<'a, Message> {
    let mine = message.from_me;
    let bg = if mine { tokens.primary_container() } else { theme::SURFACE_HIGH };
    let fg = if mine { tokens.on_primary_container() } else { theme::ON_SURFACE };
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    if !mine {
        body.push(
            text(message.sender_name.clone())
                .size(11)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
                .style(move |_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::with_alpha(fg, 0.8))
                })
                .into(),
        );
    }
    body.push(
        text(message.text.clone())
            .size(14)
            .style(move |_t: &Theme| iced::widget::text::Style { color: Some(fg) })
            .into(),
    );
    body.push(
        text(fmt_clock(message.timestamp, now))
            .size(10)
            .style(move |_t: &Theme| iced::widget::text::Style {
                color: Some(theme::with_alpha(fg, 0.65))
            })
            .into(),
    );
    let bubble = container(column(body).spacing(2))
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
            .into()
    } else {
        row![bubble, theme::space(Length::Fill, Length::Shrink)]
            .width(Length::Fill)
            .into()
    }
}
