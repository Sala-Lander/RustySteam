//! Friends list, presence and friend chat: the social subprotocol on the CM
//! connection.
//!
//! Steam pushes the friends list (`CMsgClientFriendsList`), persona state
//! (`CMsgClientPersonaState`) and incoming chat messages
//! (`CMsgClientFriendMsgIncoming`, and the newer
//! `FriendMessagesClient.IncomingMessage` service notification) on its own.
//! They arrive while other requests wait for their reply; `steam-session`
//! keeps those pushes in `take_unsolicited()`, and [`SocialState::apply`]
//! turns them into the data the UI shows. Sending a message and loading chat
//! history use the real `FriendMessages` service methods.

use std::collections::{BTreeMap, HashMap};

use prost::Message;
use steam_cm::emsg::{
    K_EMSG_CLIENT_CHANGE_STATUS, K_EMSG_CLIENT_FRIEND_MSG_INCOMING, K_EMSG_CLIENT_FRIENDS_LIST, K_EMSG_CLIENT_PERSONA_STATE,
    K_EMSG_CLIENT_REQUEST_FRIEND_DATA, K_EMSG_SERVICE_METHOD_RESPONSE,
};
use steam_protos::{
    CChatRoomChatRoomGroupRoomsChangeNotification, CChatRoomChatRoomHeaderStateNotification, CChatRoomIncomingChatMessageNotification,
    CFriendMessagesGetRecentMessagesRequest, CFriendMessagesGetRecentMessagesResponse, CFriendMessagesIncomingMessageNotification,
    CFriendMessagesSendMessageRequest, CFriendMessagesSendMessageResponse, CFriendsMessagesGetActiveMessageSessionsRequest,
    CFriendsMessagesGetActiveMessageSessionsResponse, CMsgClientChangeStatus, CMsgClientFriendMsgIncoming, CMsgClientFriendsList,
    CMsgClientPersonaState, CMsgClientRequestFriendData, CPlayerIgnoreFriendRequest, CPlayerIgnoreFriendResponse,
    ChatRoomClientNotifyChatGroupUserStateChangedNotification,
};
use steam_session::{LoggedOnSession, RawMessage, SessionError};

use crate::model::{
    account_id_from_steam_id, steam_id_from_account, AppId, BlockedFriend, ChatMessage, ChatThread, ChatTyping, Friend, FriendPresence,
    FriendsSnapshot, GroupChat, GroupChatMessage,
};

/// `EChatEntryType::k_EChatEntryTypeChatMsg` - a normal text message.
const CHAT_ENTRY_TEXT: i32 = 1;
/// `EChatEntryType::k_EChatEntryTypeTyping` - the friend is typing.
const CHAT_ENTRY_TYPING: i32 = 2;
/// How long a typing indicator stays visible without a new signal.
const TYPING_SECS: u32 = 6;

/// `EFriendRelationship::k_EFriendRelationshipFriend`.
const RELATIONSHIP_FRIEND: u32 = 3;
/// `EFriendRelationship` values for an ignored (blocked) friend.
const RELATIONSHIP_IGNORED: u32 = 5;
const RELATIONSHIP_IGNORED_FRIEND: u32 = 6;

/// One active message session as `FriendMessages.GetActiveMessageSessions`
/// reports it (used to show unread counts for conversations not opened yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSession {
    pub friend_id: u64,
    pub last_message: u32,
    pub unread: u32,
}

/// The social state of the signed-in account: friends, presence and chat.
#[derive(Debug, Default)]
pub struct SocialState {
    friends: BTreeMap<u64, Friend>,
    /// Friends the account blocked (Steam relationship ignored).
    blocked: BTreeMap<u64, BlockedFriend>,
    /// Group chats: members, messages and unread counts.
    groups: BTreeMap<u64, GroupChat>,
    open_group: u64,
    threads: HashMap<u64, ChatThread>,
    open_friend: u64,
    my_steam_id: u64,
    my_account_id: u32,
    my_name: String,
    /// Steam sent the friends list at least once this session.
    loaded: bool,
    /// Ask Steam for the persona data of all friends on the next poll.
    pub want_persona: bool,
    /// Tell Steam our own online status on the next poll.
    pub want_status: bool,
    /// Unread counts from the last `GetActiveMessageSessions` answer, for
    /// conversations that were never opened.
    active_unread: HashMap<u64, u32>,
    /// Friends who are typing right now, with the Unix time the indicator
    /// goes away.
    typing: HashMap<u64, u32>,
}

impl SocialState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a fresh session for this account (after sign-in).
    pub fn reset(&mut self, my_steam_id: u64, my_name: &str) {
        *self = Self::default();
        self.my_steam_id = my_steam_id;
        self.my_account_id = account_id_from_steam_id(my_steam_id);
        self.my_name = my_name.to_string();
        self.want_persona = true;
        self.want_status = true;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Friend steam ids of the current list, for `RequestFriendData`.
    pub fn friend_ids(&self) -> Vec<u64> {
        self.friends.keys().copied().collect()
    }

    /// Read one unsolicited push. Returns true when the visible state changed.
    pub fn apply(&mut self, message: &RawMessage) -> bool {
        match message.emsg {
            K_EMSG_CLIENT_FRIENDS_LIST => self.apply_friends_list(&message.body),
            K_EMSG_CLIENT_PERSONA_STATE => self.apply_persona_state(&message.body),
            K_EMSG_CLIENT_FRIEND_MSG_INCOMING => self.apply_classic_message(&message.body),
            K_EMSG_SERVICE_METHOD_RESPONSE => {
                let target = message.header.target_job_name.clone().unwrap_or_default();
                if target.contains("IncomingMessage") {
                    self.apply_incoming_notification(&message.body)
                } else if target.contains("IncomingChatMessage") {
                    self.apply_group_incoming(&message.body)
                } else if target.contains("NotifyChatGroupUserStateChanged") {
                    self.apply_group_user_state(&message.body)
                } else if target.contains("ChatRoomHeaderState") {
                    self.apply_group_header(&message.body)
                } else if target.contains("ChatRoomGroupRoomsChange") {
                    self.apply_group_rooms(&message.body)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn apply_friends_list(&mut self, body: &[u8]) -> bool {
        let Ok(list) = CMsgClientFriendsList::decode(body) else {
            return false;
        };
        let mut changed = false;
        let incremental = list.bincremental.unwrap_or(false);
        // A full list replaces the friend and blocked lists.
        let old_blocked = if incremental {
            BTreeMap::new()
        } else {
            std::mem::take(&mut self.blocked)
        };
        for entry in &list.friends {
            let Some(id) = entry.ulfriendid else {
                continue;
            };
            if id == 0 || id == self.my_steam_id {
                continue;
            }
            let relationship = entry.efriendrelationship.unwrap_or(0);
            if relationship == RELATIONSHIP_FRIEND {
                if self.blocked.remove(&id).is_some() {
                    changed = true;
                }
                if let std::collections::btree_map::Entry::Vacant(slot) = self.friends.entry(id) {
                    let name = old_blocked
                        .get(&id)
                        .map(|blocked| blocked.name.clone())
                        .unwrap_or_else(|| format!("Steam user {}", account_id_from_steam_id(id)));
                    slot.insert(Friend {
                        steam_id: id,
                        account_id: account_id_from_steam_id(id),
                        name,
                        presence: FriendPresence::Offline,
                        game_name: String::new(),
                        playing_app: None,
                        last_seen_unix: 0,
                        rich_presence: Vec::new(),
                        server: String::new(),
                    });
                    changed = true;
                }
            } else if relationship == RELATIONSHIP_IGNORED || relationship == RELATIONSHIP_IGNORED_FRIEND {
                let name = self
                    .friends
                    .remove(&id)
                    .map(|friend| friend.name)
                    .or_else(|| old_blocked.get(&id).map(|blocked| blocked.name.clone()))
                    .unwrap_or_else(|| format!("Steam user {}", account_id_from_steam_id(id)));
                if self.blocked.insert(id, BlockedFriend { steam_id: id, name }).is_none() {
                    changed = true;
                }
            } else if self.friends.remove(&id).is_some() {
                changed = true;
            }
        }
        if !incremental {
            self.loaded = true;
        }
        if changed {
            self.want_persona = true;
        }
        changed || !list.friends.is_empty()
    }

    fn apply_persona_state(&mut self, body: &[u8]) -> bool {
        let Ok(state) = CMsgClientPersonaState::decode(body) else {
            return false;
        };
        let now = crate::library::unix_now() as u32;
        let mut changed = false;
        for entry in &state.friends {
            let Some(id) = entry.friendid else {
                continue;
            };
            if id == self.my_steam_id || id == 0 {
                continue;
            }
            let Some(friend) = self.friends.get_mut(&id) else {
                continue;
            };
            if let Some(name) = entry.player_name.as_ref().filter(|name| !name.trim().is_empty()) {
                if friend.name != *name {
                    friend.name = name.clone();
                    changed = true;
                }
            }
            if let Some(state) = entry.persona_state {
                let presence = FriendPresence::from_steam(state);
                if friend.presence != presence {
                    friend.presence = presence;
                    changed = true;
                }
                if presence == FriendPresence::Offline {
                    if friend.playing_app.take().is_some() {
                        changed = true;
                    }
                    if !friend.game_name.is_empty() {
                        friend.game_name.clear();
                        changed = true;
                    }
                    if friend.last_seen_unix == 0 {
                        friend.last_seen_unix = entry.last_seen_online.or(entry.last_logoff).unwrap_or(now);
                    }
                }
            }
            if let Some(app_id) = entry.game_played_app_id.filter(|id| *id != 0) {
                if friend.playing_app != Some(AppId(app_id)) {
                    friend.playing_app = Some(AppId(app_id));
                    changed = true;
                }
            }
            if let Some(game_name) = entry.game_name.as_ref().filter(|name| !name.trim().is_empty()) {
                if friend.game_name != *game_name {
                    friend.game_name = game_name.clone();
                    changed = true;
                }
            }
            let rich: Vec<(String, String)> = entry
                .rich_presence
                .iter()
                .filter_map(|kv| {
                    let key = kv.key.clone()?;
                    if key.trim().is_empty() {
                        return None;
                    }
                    Some((key, kv.value.clone().unwrap_or_default()))
                })
                .collect();
            if friend.rich_presence != rich {
                friend.rich_presence = rich;
                changed = true;
            }
            let server = match (entry.game_server_ip, entry.game_server_port) {
                (Some(ip), Some(port)) if ip != 0 && port != 0 => {
                    let bytes = ip.to_be_bytes();
                    format!("{}.{}.{}.{}:{port}", bytes[0], bytes[1], bytes[2], bytes[3])
                }
                _ => String::new(),
            };
            if friend.server != server {
                friend.server = server;
                changed = true;
            }
            if let Some(seen) = entry.last_seen_online.filter(|seen| *seen != 0) {
                if friend.last_seen_unix != seen {
                    friend.last_seen_unix = seen;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Remember that `friend_id` is typing for a few seconds.
    fn mark_typing(&mut self, friend_id: u64) -> bool {
        if friend_id == 0 || friend_id == self.my_steam_id {
            return false;
        }
        let until = crate::library::unix_now() as u32 + TYPING_SECS;
        self.typing.insert(friend_id, until);
        true
    }

    fn apply_classic_message(&mut self, body: &[u8]) -> bool {
        let Ok(incoming) = CMsgClientFriendMsgIncoming::decode(body) else {
            return false;
        };
        let Some(from) = incoming.steamid_from else {
            return false;
        };
        let entry_type = incoming.chat_entry_type.unwrap_or(CHAT_ENTRY_TEXT);
        if entry_type == CHAT_ENTRY_TYPING {
            return self.mark_typing(from);
        }
        if entry_type != CHAT_ENTRY_TEXT {
            return false;
        }
        let text = incoming
            .message
            .as_ref()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default();
        if text.is_empty() {
            return false;
        }
        let from_me = from == self.my_steam_id;
        let timestamp = incoming.rtime32_server_timestamp.unwrap_or_else(|| crate::library::unix_now() as u32);
        self.add_message(
            from,
            ChatMessage {
                from_me,
                timestamp,
                ordinal: 0,
                text,
            },
        )
    }

    fn apply_incoming_notification(&mut self, body: &[u8]) -> bool {
        let Ok(note) = CFriendMessagesIncomingMessageNotification::decode(body) else {
            return false;
        };
        let Some(from) = note.steamid_friend else {
            return false;
        };
        let local_echo = note.local_echo.unwrap_or(false);
        let entry_type = note.chat_entry_type.unwrap_or(CHAT_ENTRY_TEXT);
        if entry_type == CHAT_ENTRY_TYPING {
            let from_me = local_echo || from == self.my_steam_id;
            return !from_me && self.mark_typing(from);
        }
        if entry_type != CHAT_ENTRY_TEXT {
            return false;
        }
        let text = note
            .message
            .clone()
            .or_else(|| note.message_no_bbcode.clone())
            .unwrap_or_default();
        if text.is_empty() {
            return false;
        }
        let local_echo = note.local_echo.unwrap_or(false);
        let from_me = local_echo || from == self.my_steam_id;
        let timestamp = note.rtime32_server_timestamp.unwrap_or_else(|| crate::library::unix_now() as u32);
        self.add_message(
            from,
            ChatMessage {
                from_me,
                timestamp,
                ordinal: note.ordinal.unwrap_or(0),
                text,
            },
        )
    }

    /// Add a message to the conversation with `friend_id`. Returns true when
    /// it was new. Blocked friends are ignored.
    fn add_message(&mut self, friend_id: u64, message: ChatMessage) -> bool {
        if friend_id == 0 || self.blocked.contains_key(&friend_id) {
            return false;
        }
        // A real message means the friend stopped typing.
        self.typing.remove(&friend_id);
        let open = self.open_friend == friend_id;
        let thread = self.threads.entry(friend_id).or_insert_with(|| ChatThread {
            friend_id,
            ..ChatThread::default()
        });
        if !push_unique(&mut thread.messages, message.clone()) {
            return false;
        }
        if !message.from_me {
            if open {
                thread.unread = 0;
            } else {
                thread.unread = thread.unread.saturating_add(1);
            }
            self.active_unread.remove(&friend_id);
        }
        true
    }

    /// Mark a conversation as open (clears its unread count).
    pub fn open(&mut self, friend_id: u64) -> bool {
        let mut changed = self.open_friend != friend_id || self.open_group != 0;
        self.open_friend = friend_id;
        self.open_group = 0;
        self.active_unread.remove(&friend_id);
        if let Some(thread) = self.threads.get_mut(&friend_id) {
            if thread.unread != 0 {
                thread.unread = 0;
                changed = true;
            }
        }
        changed
    }

    /// Replace the loaded history of a conversation with `messages`.
    pub fn set_history(&mut self, friend_id: u64, messages: Vec<ChatMessage>) {
        let thread = self.threads.entry(friend_id).or_insert_with(|| ChatThread {
            friend_id,
            ..ChatThread::default()
        });
        let mut merged = messages;
        for existing in &thread.messages {
            push_unique(&mut merged, existing.clone());
        }
        merged.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then(a.ordinal.cmp(&b.ordinal)));
        thread.messages = merged;
        thread.loaded = true;
    }

    pub fn add_outgoing(&mut self, friend_id: u64, message: ChatMessage) {
        let _ = self.add_message(friend_id, message);
    }

    /// Apply the unread counts of `GetActiveMessageSessions` for threads
    /// that were never opened.
    pub fn apply_active_sessions(&mut self, sessions: &[ActiveSession]) -> bool {
        let mut changed = false;
        for session in sessions {
            if session.friend_id == 0 || session.friend_id == self.open_friend {
                continue;
            }
            if self.threads.contains_key(&session.friend_id) {
                continue;
            }
            let previous = self.active_unread.get(&session.friend_id).copied().unwrap_or(0);
            if previous != session.unread {
                self.active_unread.insert(session.friend_id, session.unread);
                changed = true;
            }
        }
        changed
    }

    // -- blocked friends --------------------------------------------------

    /// Remember that a friend is blocked (or no longer blocked) after Steam
    /// accepted the ignore/unignore request.
    pub fn mark_blocked(&mut self, friend_id: u64, blocked: bool, name: Option<String>) -> bool {
        if friend_id == 0 {
            return false;
        }
        if blocked {
            let removed = self.friends.remove(&friend_id);
            let display = name
                .or_else(|| removed.as_ref().map(|friend| friend.name.clone()))
                .or_else(|| self.blocked.get(&friend_id).map(|entry| entry.name.clone()))
                .unwrap_or_else(|| format!("Steam user {}", account_id_from_steam_id(friend_id)));
            self.blocked.insert(friend_id, BlockedFriend { steam_id: friend_id, name: display });
            self.typing.remove(&friend_id);
            if self.open_friend == friend_id {
                self.open_friend = 0;
            }
            true
        } else {
            let Some(old) = self.blocked.remove(&friend_id) else {
                return false;
            };
            if let std::collections::btree_map::Entry::Vacant(entry) = self.friends.entry(friend_id) {
                entry.insert(Friend {
                    steam_id: friend_id,
                    account_id: account_id_from_steam_id(friend_id),
                    name: old.name,
                    presence: FriendPresence::Offline,
                    game_name: String::new(),
                    playing_app: None,
                    last_seen_unix: 0,
                    rich_presence: Vec::new(),
                    server: String::new(),
                });
                self.want_persona = true;
            }
            true
        }
    }

    // -- group chat -------------------------------------------------------

    /// Replace the group list with a fresh `GetMyChatRoomGroups` answer,
    /// keeping the loaded messages, members and unread counts of groups
    /// that are still there.
    pub fn set_groups(&mut self, fresh: Vec<GroupChat>) -> bool {
        let mut next: BTreeMap<u64, GroupChat> = BTreeMap::new();
        for group in fresh {
            if group.id == 0 {
                continue;
            }
            let merged = if let Some(mut existing) = self.groups.remove(&group.id) {
                if !group.name.trim().is_empty() {
                    existing.name = group.name;
                }
                if group.chat_id != 0 {
                    existing.chat_id = group.chat_id;
                }
                existing
            } else {
                group
            };
            next.insert(merged.id, merged);
        }
        // Keep the open group when the list arrived without it.
        if self.open_group != 0 && !next.contains_key(&self.open_group) {
            if let Some(open) = self.groups.remove(&self.open_group) {
                next.insert(open.id, open);
            }
        }
        let changed = next != self.groups;
        self.groups = next;
        changed
    }

    /// Merge the details of one group (name, channel, members, messages).
    pub fn apply_group(&mut self, group: GroupChat) -> bool {
        if group.id == 0 {
            return false;
        }
        let entry = self.groups.entry(group.id).or_insert_with(|| GroupChat {
            id: group.id,
            ..GroupChat::default()
        });
        let mut changed = false;
        if !group.name.trim().is_empty() && entry.name != group.name {
            entry.name = group.name.clone();
            changed = true;
        }
        if group.chat_id != 0 && entry.chat_id != group.chat_id {
            entry.chat_id = group.chat_id;
            changed = true;
        }
        if !group.members.is_empty() {
            entry.members = group.members;
            changed = true;
        }
        for message in group.messages {
            changed |= push_unique_group(&mut entry.messages, message);
        }
        if group.loaded && !entry.loaded {
            entry.loaded = true;
            changed = true;
        }
        changed
    }

    /// The text channel of a group chat (0 when the group is unknown).
    pub fn group_chat_id(&self, group_id: u64) -> u64 {
        self.groups.get(&group_id).map(|group| group.chat_id).unwrap_or(0)
    }

    /// Open a group chat (clears its unread count and closes a friend chat).
    pub fn open_group(&mut self, group_id: u64) -> bool {
        let mut changed = self.open_group != group_id || self.open_friend != 0;
        self.open_group = group_id;
        self.open_friend = 0;
        if let Some(group) = self.groups.get_mut(&group_id) {
            if group.unread != 0 {
                group.unread = 0;
                changed = true;
            }
        }
        changed
    }

    pub fn remove_group(&mut self, group_id: u64) -> bool {
        let removed = self.groups.remove(&group_id).is_some();
        if self.open_group == group_id {
            self.open_group = 0;
        }
        removed
    }

    /// Add a message to a group chat. Returns true when it was new.
    pub fn add_group_message(&mut self, group_id: u64, message: GroupChatMessage) -> bool {
        if group_id == 0 {
            return false;
        }
        let open = self.open_group == group_id;
        let group = self.groups.entry(group_id).or_insert_with(|| GroupChat {
            id: group_id,
            name: "Group chat".to_string(),
            ..GroupChat::default()
        });
        if !push_unique_group(&mut group.messages, message.clone()) {
            return false;
        }
        if !message.from_me && !open {
            group.unread = group.unread.saturating_add(1);
        }
        true
    }

    fn apply_group_incoming(&mut self, body: &[u8]) -> bool {
        let Ok(note) = CChatRoomIncomingChatMessageNotification::decode(body) else {
            return false;
        };
        let group_id = note.chat_group_id.unwrap_or(0);
        if group_id == 0 {
            return false;
        }
        let raw = note
            .message
            .clone()
            .or_else(|| note.message_no_bbcode.clone())
            .unwrap_or_default();
        let text = steam_store::clean_text(&raw);
        if text.is_empty() {
            return false;
        }
        let sender = note.steamid_sender.unwrap_or(0);
        let from_me = sender == self.my_steam_id && sender != 0;
        self.add_group_message(
            group_id,
            GroupChatMessage {
                from_me,
                sender_id: sender,
                sender_name: String::new(),
                timestamp: note.timestamp.unwrap_or_else(|| crate::library::unix_now() as u32),
                ordinal: note.ordinal.unwrap_or(0),
                text,
            },
        )
    }

    fn apply_group_user_state(&mut self, body: &[u8]) -> bool {
        let Ok(note) = ChatRoomClientNotifyChatGroupUserStateChangedNotification::decode(body) else {
            return false;
        };
        let summary = note.group_summary.clone().unwrap_or_default();
        let group_id = note.chat_group_id.filter(|id| *id != 0).or(summary.chat_group_id).unwrap_or(0);
        if group_id == 0 {
            return false;
        }
        self.apply_group(GroupChat {
            id: group_id,
            name: summary.chat_group_name.unwrap_or_default(),
            chat_id: summary.default_chat_id.unwrap_or(0),
            ..GroupChat::default()
        })
    }

    fn apply_group_header(&mut self, body: &[u8]) -> bool {
        let Ok(note) = CChatRoomChatRoomHeaderStateNotification::decode(body) else {
            return false;
        };
        let Some(header) = note.header_state else {
            return false;
        };
        let group_id = header.chat_group_id.unwrap_or(0);
        if group_id == 0 {
            return false;
        }
        self.apply_group(GroupChat {
            id: group_id,
            name: header.chat_name.unwrap_or_default(),
            ..GroupChat::default()
        })
    }

    fn apply_group_rooms(&mut self, body: &[u8]) -> bool {
        let Ok(note) = CChatRoomChatRoomGroupRoomsChangeNotification::decode(body) else {
            return false;
        };
        let group_id = note.chat_group_id.unwrap_or(0);
        let chat_id = note.default_chat_id.unwrap_or(0);
        if group_id == 0 || chat_id == 0 {
            return false;
        }
        let Some(group) = self.groups.get_mut(&group_id) else {
            return false;
        };
        if group.chat_id == chat_id {
            return false;
        }
        group.chat_id = chat_id;
        true
    }

    /// Name, presence and game of a SteamID for the group snapshot.
    fn display_of(&self, steam_id: u64) -> (String, FriendPresence, String) {
        if steam_id == self.my_steam_id && steam_id != 0 {
            return (self.my_name.clone(), FriendPresence::Online, String::new());
        }
        if let Some(friend) = self.friends.get(&steam_id) {
            return (friend.name.clone(), friend.presence, friend.game_name.clone());
        }
        if let Some(blocked) = self.blocked.get(&steam_id) {
            return (blocked.name.clone(), FriendPresence::Offline, String::new());
        }
        (
            format!("Steam user {}", account_id_from_steam_id(steam_id)),
            FriendPresence::Offline,
            String::new(),
        )
    }

    pub fn snapshot(&self) -> FriendsSnapshot {
        let mut friends: Vec<Friend> = self.friends.values().cloned().collect();
        friends.sort_by(|a, b| {
            b.presence
                .is_online()
                .cmp(&a.presence.is_online())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then(a.steam_id.cmp(&b.steam_id))
        });
        // Threads are included for every conversation that has messages or
        // was loaded, plus the open one.
        let mut threads: Vec<ChatThread> = self
            .threads
            .values()
            .map(|thread| {
                let mut copy = thread.clone();
                if copy.unread == 0 {
                    copy.unread = self.active_unread.get(&thread.friend_id).copied().unwrap_or(0);
                }
                copy
            })
            .filter(|thread| thread.loaded || !thread.messages.is_empty() || thread.unread > 0 || thread.friend_id == self.open_friend)
            .collect();
        for (friend_id, unread) in &self.active_unread {
            if *unread > 0 && !threads.iter().any(|thread| thread.friend_id == *friend_id) {
                threads.push(ChatThread {
                    friend_id: *friend_id,
                    messages: Vec::new(),
                    unread: *unread,
                    loaded: false,
                });
            }
        }
        threads.sort_by_key(|thread| thread.friend_id);
        let mut blocked: Vec<BlockedFriend> = self.blocked.values().cloned().collect();
        blocked.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.steam_id.cmp(&b.steam_id)));
        let mut groups: Vec<GroupChat> = self
            .groups
            .values()
            .map(|group| {
                let mut copy = group.clone();
                for member in &mut copy.members {
                    let (name, presence, game) = self.display_of(member.steam_id);
                    member.name = name;
                    member.presence = presence;
                    member.game_name = game;
                }
                for message in &mut copy.messages {
                    let (name, _, _) = self.display_of(message.sender_id);
                    message.sender_name = name;
                }
                copy
            })
            .collect();
        groups.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        let unread_total: u32 = threads.iter().map(|thread| thread.unread).sum::<u32>()
            + groups.iter().map(|group| group.unread).sum::<u32>();
        let now = crate::library::unix_now() as u32;
        let typing: Vec<ChatTyping> = self
            .typing
            .iter()
            .filter(|(_, until)| **until > now)
            .map(|(friend_id, until)| ChatTyping {
                friend_id: *friend_id,
                until_unix: *until,
            })
            .collect();
        FriendsSnapshot {
            friends,
            typing,
            threads,
            open_friend: self.open_friend,
            unread_total,
            loaded: self.loaded,
            blocked,
            groups,
            open_group: self.open_group,
        }
    }
}

/// Add a group message to a sorted list unless the same message is already
/// there.
fn push_unique_group(list: &mut Vec<GroupChatMessage>, message: GroupChatMessage) -> bool {
    let duplicate = list.iter().any(|existing| {
        existing.timestamp == message.timestamp
            && existing.sender_id == message.sender_id
            && (existing.text == message.text || (existing.ordinal != 0 && existing.ordinal == message.ordinal))
    });
    if duplicate {
        return false;
    }
    list.push(message);
    list.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then(a.ordinal.cmp(&b.ordinal)));
    true
}

/// Add a message to a sorted list unless the same message is already there.
fn push_unique(list: &mut Vec<ChatMessage>, message: ChatMessage) -> bool {
    let duplicate = list.iter().any(|existing| {
        existing.timestamp == message.timestamp
            && existing.from_me == message.from_me
            && (existing.text == message.text
                || (existing.ordinal != 0 && existing.ordinal == message.ordinal))
    });
    if duplicate {
        return false;
    }
    list.push(message);
    list.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then(a.ordinal.cmp(&b.ordinal)));
    true
}

/// Ask Steam for the persona data (name, presence, game) of these friends.
/// The answer arrives later as a `CMsgClientPersonaState` push.
pub async fn request_friend_data(session: &mut LoggedOnSession, friends: &[u64]) -> Result<(), SessionError> {
    if friends.is_empty() {
        return Ok(());
    }
    let request = CMsgClientRequestFriendData {
        persona_state_requested: Some(u32::MAX),
        friends: friends.to_vec(),
    };
    session.send_message(K_EMSG_CLIENT_REQUEST_FRIEND_DATA, &request).await
}

/// Tell Steam we are online (persona state 1) with this player name.
pub async fn set_online(session: &mut LoggedOnSession, name: &str) -> Result<(), SessionError> {
    let request = CMsgClientChangeStatus {
        persona_state: Some(1),
        player_name: Some(name.to_string()),
        persona_set_by_user: Some(true),
        persona_state_flags: Some(0),
        need_persona_response: Some(false),
        ..Default::default()
    };
    session.send_message(K_EMSG_CLIENT_CHANGE_STATUS, &request).await
}

/// Fetch the active message sessions (unread counts and last message time).
pub async fn fetch_active_sessions(session: &mut LoggedOnSession) -> Result<Vec<ActiveSession>, SessionError> {
    let request = CFriendsMessagesGetActiveMessageSessionsRequest {
        lastmessage_since: Some(0),
        only_sessions_with_messages: Some(false),
    };
    let response: CFriendsMessagesGetActiveMessageSessionsResponse = session
        .call_service_method("FriendMessages.GetActiveMessageSessions#1", &request)
        .await?;
    Ok(response
        .message_sessions
        .into_iter()
        .filter_map(|session| {
            let account_id = session.accountid_friend?;
            if account_id == 0 {
                return None;
            }
            Some(ActiveSession {
                friend_id: steam_id_from_account(account_id),
                last_message: session.last_message.unwrap_or(0),
                unread: session.unread_message_count.unwrap_or(0),
            })
        })
        .collect())
}

/// Load the recent chat history between the signed-in account and a friend.
pub async fn load_recent_messages(
    session: &mut LoggedOnSession,
    my_steam_id: u64,
    friend_id: u64,
) -> Result<Vec<ChatMessage>, SessionError> {
    let request = CFriendMessagesGetRecentMessagesRequest {
        steamid1: Some(my_steam_id),
        steamid2: Some(friend_id),
        count: Some(50),
        most_recent_conversation: Some(false),
        bbcode_format: Some(false),
        ..Default::default()
    };
    let response: CFriendMessagesGetRecentMessagesResponse = session
        .call_service_method("FriendMessages.GetRecentMessages#1", &request)
        .await?;
    let my_account = account_id_from_steam_id(my_steam_id);
    Ok(response
        .messages
        .into_iter()
        .filter_map(|message| {
            let text = message.message?;
            if text.is_empty() {
                return None;
            }
            Some(ChatMessage {
                from_me: message.accountid == Some(my_account),
                timestamp: message.timestamp.unwrap_or(0),
                ordinal: message.ordinal.unwrap_or(0),
                text,
            })
        })
        .collect())
}

/// Block (`unignore = false`) or unblock (`unignore = true`) a friend through
/// `Player.IgnoreFriend`. Steam keeps the block on the account.
pub async fn ignore_friend(session: &mut LoggedOnSession, friend_id: u64, unignore: bool) -> Result<(), SessionError> {
    let request = CPlayerIgnoreFriendRequest {
        steamid: Some(friend_id),
        unignore: Some(unignore),
    };
    let _: CPlayerIgnoreFriendResponse = session
        .call_service_method("Player.IgnoreFriend#1", &request)
        .await?;
    Ok(())
}

/// Send a chat message to a friend through `FriendMessages.SendMessage`.
/// Returns the message as the server stored it (with its server time and
/// ordinal), ready to append to the conversation.
pub async fn send_message(session: &mut LoggedOnSession, friend_id: u64, text: &str) -> Result<ChatMessage, SessionError> {
    let now = crate::library::unix_now();
    let request = CFriendMessagesSendMessageRequest {
        steamid: Some(friend_id),
        chat_entry_type: Some(CHAT_ENTRY_TEXT),
        message: Some(text.to_string()),
        contains_bbcode: Some(false),
        echo_to_sender: Some(false),
        low_priority: Some(false),
        ..Default::default()
    };
    let response: CFriendMessagesSendMessageResponse = session
        .call_service_method("FriendMessages.SendMessage#1", &request)
        .await?;
    let stored = response
        .modified_message
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| text.to_string());
    Ok(ChatMessage {
        from_me: true,
        timestamp: response.server_timestamp.unwrap_or(now as u32),
        ordinal: response.ordinal.unwrap_or(0),
        text: stored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(emsg: u32, body: Vec<u8>) -> RawMessage {
        RawMessage {
            emsg,
            header: steam_protos::CMsgProtoBufHeader::default(),
            body,
        }
    }

    #[test]
    fn friends_list_builds_and_updates() {
        let mut state = SocialState::new();
        state.reset(76_561_197_960_265_728 + 7, "Me");
        let friend = 76_561_197_960_265_728 + 42;
        let list = CMsgClientFriendsList {
            bincremental: Some(false),
            friends: vec![steam_protos::c_msg_client_friends_list::Friend {
                ulfriendid: Some(friend),
                efriendrelationship: Some(RELATIONSHIP_FRIEND),
            }],
            ..Default::default()
        };
        let changed = state.apply(&raw(K_EMSG_CLIENT_FRIENDS_LIST, list.encode_to_vec()));
        assert!(changed);
        assert_eq!(state.friends.len(), 1);
        assert!(state.want_persona);
        let snap = state.snapshot();
        assert_eq!(snap.friends[0].account_id, 42);
    }

    #[test]
    fn incoming_message_adds_unread_until_opened() {
        let mut state = SocialState::new();
        state.reset(76_561_197_960_265_728 + 7, "Me");
        let friend = 76_561_197_960_265_728 + 42;
        let incoming = CMsgClientFriendMsgIncoming {
            steamid_from: Some(friend),
            chat_entry_type: Some(1),
            from_limited_account: Some(false),
            message: Some(b"hi there".to_vec().into()),
            rtime32_server_timestamp: Some(1_700_000_100),
        };
        assert!(state.apply(&raw(K_EMSG_CLIENT_FRIEND_MSG_INCOMING, incoming.encode_to_vec())));
        let snap = state.snapshot();
        assert_eq!(snap.unread_total, 1);
        assert_eq!(snap.threads[0].messages[0].text, "hi there");
        state.open(friend);
        assert_eq!(state.snapshot().unread_total, 0);
    }

    #[test]
    fn outgoing_echo_is_not_counted_as_unread() {
        let mut state = SocialState::new();
        state.reset(76_561_197_960_265_728 + 7, "Me");
        let friend = 76_561_197_960_265_728 + 42;
        let note = CFriendMessagesIncomingMessageNotification {
            steamid_friend: Some(friend),
            chat_entry_type: Some(1),
            message: Some("hello".into()),
            rtime32_server_timestamp: Some(1_700_000_200),
            ordinal: Some(3),
            local_echo: Some(true),
            ..Default::default()
        };
        let mut message = raw(K_EMSG_SERVICE_METHOD_RESPONSE, note.encode_to_vec());
        message.header.target_job_name = Some("FriendMessagesClient.IncomingMessage#1".into());
        state.apply(&message);
        let snap = state.snapshot();
        assert_eq!(snap.unread_total, 0);
        assert!(snap.threads[0].messages[0].from_me);
    }
}
