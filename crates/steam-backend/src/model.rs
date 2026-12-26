//! The data the UI and the backend talk about: games, downloads, accounts
//! and settings. Plain Rust types with no UI toolkit in them, so the
//! backend stays independent of iced.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const MB: f64 = 1024.0 * 1024.0;

pub fn mb_to_bytes(mb: f32) -> u64 {
    (mb.max(0.0) as f64 * MB) as u64
}

pub fn bytes_as_mb(bytes: u64) -> f32 {
    (bytes as f64 / MB) as f32
}

/// "9420" MB -> "9.2 GB"; smaller sizes stay in MB.
pub fn size_label(bytes: u64) -> String {
    let mb = bytes_as_mb(bytes);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{} MB", mb.max(0.0).round() as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppId(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub struct DepotInfo {
    pub id: u32,
    pub name: String,
    pub note: String,
}

/// Where a game stands locally.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallStatus {
    NotInstalled,
    /// Queued behind another download.
    Queued,
    Installing { progress: Progress },
    /// Checking the installed files; broken files are downloaded again.
    Verifying { progress: Progress },
    /// Downloading a newer build of an installed game. The game stays
    /// installed; only changed files are downloaded.
    Updating { progress: Progress },
    /// Download paused by the user (keeps its progress; the wave freezes).
    Paused { progress: Progress },
    Installed { install_dir: PathBuf, size_on_disk_bytes: u64 },
    Launching,
    Running,
    Failed { message: String },
}

impl InstallStatus {
    pub fn is_installed_or_better(&self) -> bool {
        matches!(self, InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running)
    }

    pub fn is_downloading(&self) -> bool {
        matches!(
            self,
            InstallStatus::Installing { .. } | InstallStatus::Paused { .. } | InstallStatus::Updating { .. }
        )
    }

    pub fn is_verifying(&self) -> bool {
        matches!(self, InstallStatus::Verifying { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total == 0 {
            0.0
        } else {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn percent_floor(&self) -> u32 {
        (self.fraction() * 100.0).floor() as u32
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub app_id: AppId,
    pub name: String,
    /// PICS `common.type` (Game/DLC/...); kept for the data model.
    pub kind: String,
    pub developer: String,
    pub genre: String,
    pub description: String,
    pub size_mb: f32,
    pub size_label: String,
    /// "0 min", "22 hr", or "—" when never played.
    pub playtime: String,
    /// "Today", "Yesterday", "3 days ago", or "—".
    pub last_played: String,
    /// Raw last-played time (Unix seconds), 0 when never played. Used for
    /// sorting the list.
    pub last_played_unix: u64,
    /// Raw playtime in minutes, 0 when never played. Used for sorting.
    pub playtime_minutes: i32,
    /// When the game was installed on this PC (Unix seconds), 0 when it is
    /// not installed or the time is unknown. Used for sorting.
    pub installed_unix: u64,
    pub depots: Vec<DepotInfo>,
    /// Extra explanation above the depot table.
    pub depots_intro: Option<String>,
    /// Local cover image, when the backend downloaded it.
    pub cover_path: Option<String>,
    /// Local wide hero image, when the backend downloaded it.
    pub hero_path: Option<String>,
    /// Extra arguments passed to the game when it starts.
    pub launch_options: String,
    pub status: InstallStatus,
}

impl Game {
    pub fn is_playing(&self) -> bool {
        self.status == InstallStatus::Running
    }
}

/// The signed-in account.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub persona_name: String,
    pub steam_id: u64,
}

impl Account {
    pub fn initial(&self) -> String {
        self.persona_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn steam_id_label(&self) -> String {
        format!("SteamID {}", self.steam_id)
    }
}

/// A download that finished in this session, shown on the Downloads screen.
#[derive(Debug, Clone, PartialEq)]
pub struct CompletedItem {
    pub title: String,
    pub size_label: String,
}

/// Download speed cap chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpeedLimit {
    #[default]
    Unlimited,
    Ten,
    Five,
}

impl SpeedLimit {
    pub const ALL: [SpeedLimit; 3] = [SpeedLimit::Unlimited, SpeedLimit::Ten, SpeedLimit::Five];

    pub fn label(self) -> &'static str {
        match self {
            SpeedLimit::Unlimited => "Unlimited",
            SpeedLimit::Ten => "10 MB/s",
            SpeedLimit::Five => "5 MB/s",
        }
    }

    /// The cap in bytes per second; `None` means no cap.
    pub fn bytes_per_sec(self) -> Option<u64> {
        match self {
            SpeedLimit::Unlimited => None,
            SpeedLimit::Ten => Some(mb_to_bytes(10.0)),
            SpeedLimit::Five => Some(mb_to_bytes(5.0)),
        }
    }
}

/// A time window in which a lower download speed limit applies. Hours are
/// local time (`start_hour` up to and not including `end_hour`). A window
/// that runs past midnight (for example 22 to 6) wraps around.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeedSchedule {
    pub enabled: bool,
    pub start_hour: u8,
    pub end_hour: u8,
    pub limit: SpeedLimit,
}

impl Default for SpeedSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            start_hour: 22,
            end_hour: 6,
            limit: SpeedLimit::Ten,
        }
    }
}

impl SpeedSchedule {
    /// True when the schedule lowers the limit at this hour (0..23).
    pub fn applies_at(&self, hour: u8) -> bool {
        if !self.enabled {
            return false;
        }
        let hour = hour.min(23);
        let start = self.start_hour.min(23);
        let end = self.end_hour.min(24);
        if start == end {
            return false;
        }
        if start < end {
            hour >= start && hour < end
        } else {
            hour >= start || hour < end
        }
    }

    /// True when the schedule is active right now (local time on Windows).
    pub fn active_now(&self) -> bool {
        self.applies_at(current_local_hour())
    }

    /// Short line for the Settings card, e.g. "22:00 to 06:00 · 10 MB/s".
    pub fn label(&self) -> String {
        format!(
            "{:02}:00 to {:02}:00 · {}",
            self.start_hour.min(23),
            self.end_hour.min(24),
            self.limit.label()
        )
    }
}

/// The current hour (0..23) in the local time zone. On Windows this is the
/// real local time; other systems use UTC (development builds only).
pub fn current_local_hour() -> u8 {
    #[cfg(windows)]
    {
        let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        return time.wHour as u8;
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        ((secs / 3600) % 24) as u8
    }
}

/// The whole library as the backend sees it at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct LibrarySnapshot {
    pub games: Vec<Game>,
    /// Installed games (from this client's own install folder) that have a
    /// newer build on Steam. Sorted by app id.
    pub updates: Vec<AppId>,
    /// Queued downloads in the order they will start.
    pub queue: Vec<AppId>,
    pub completed: Vec<CompletedItem>,
    pub install_dir: String,
    /// Real disk space of the drive that holds the install folder (0 when
    /// the drive could not be read).
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,
    /// Drive label, e.g. "C:" on Windows or "/" elsewhere.
    pub disk_label: String,
}

// -- friends and chat --------------------------------------------------------

/// The SteamID64 base every individual account id (the low 32 bits) sits on.
pub const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;

/// The 64-bit SteamID of an account from its 32-bit account id.
pub fn steam_id_from_account(account_id: u32) -> u64 {
    STEAM_ID_BASE + account_id as u64
}

/// The 32-bit account id part of a 64-bit SteamID.
pub fn account_id_from_steam_id(steam_id: u64) -> u32 {
    (steam_id & 0xFFFF_FFFF) as u32
}

/// How a friend shows up right now (Steam `EPersonaState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendPresence {
    Offline,
    Online,
    Busy,
    Away,
    Snooze,
    LookingToTrade,
    LookingToPlay,
}

impl FriendPresence {
    /// Map Steam's numeric persona state (0..6) to a presence value.
    pub fn from_steam(state: u32) -> Self {
        match state {
            1 => FriendPresence::Online,
            2 => FriendPresence::Busy,
            3 => FriendPresence::Away,
            4 => FriendPresence::Snooze,
            5 => FriendPresence::LookingToTrade,
            6 => FriendPresence::LookingToPlay,
            _ => FriendPresence::Offline,
        }
    }

    pub fn is_online(self) -> bool {
        self != FriendPresence::Offline
    }

    pub fn label(self) -> &'static str {
        match self {
            FriendPresence::Offline => "Offline",
            FriendPresence::Online => "Online",
            FriendPresence::Busy => "Busy",
            FriendPresence::Away => "Away",
            FriendPresence::Snooze => "Snooze",
            FriendPresence::LookingToTrade => "Looking to trade",
            FriendPresence::LookingToPlay => "Looking to play",
        }
    }
}

/// One friend on the account's friends list.
#[derive(Debug, Clone, PartialEq)]
pub struct Friend {
    pub steam_id: u64,
    pub account_id: u32,
    pub name: String,
    pub presence: FriendPresence,
    /// Name of the game the friend is playing, when Steam sent one.
    pub game_name: String,
    /// App id of the game the friend is playing, when known.
    pub playing_app: Option<AppId>,
    /// Last time the friend was seen online (Unix seconds), 0 when unknown.
    pub last_seen_unix: u32,
    /// "In game" details Steam sends with the persona state: the rich
    /// presence lines (key, value) of the game the friend is playing.
    pub rich_presence: Vec<(String, String)>,
    /// The game server the friend plays on ("ip:port"), when Steam sent one.
    pub server: String,
}

/// A friend the account blocked (ignored). Steam keeps the block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockedFriend {
    pub steam_id: u64,
    pub name: String,
}

/// One game on a friend's profile, with playtime.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileGame {
    pub app_id: u32,
    pub name: String,
    /// Minutes played in total.
    pub playtime_minutes: u32,
    pub icon_url: String,
}

/// A friend's Steam profile: avatar, status, and their games with hours.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FriendProfile {
    pub friend_id: u64,
    pub name: String,
    pub avatar_url: String,
    /// Online state line from the Steam Community profile ("online", ...).
    pub online_state: String,
    /// The personal status message ("stateMessage").
    pub status_message: String,
    /// "public", "friendsonly" or "private".
    pub privacy: String,
    pub member_since: String,
    pub location: String,
    /// Most played games, most hours first.
    pub games: Vec<ProfileGame>,
    pub game_count: u32,
    /// Total hours over all games, in minutes.
    pub total_minutes: u32,
    /// Extra note for the profile, e.g. why the game list is empty.
    pub note: String,
    /// Why the profile could not be loaded, when it failed.
    pub error: Option<String>,
}

impl Friend {
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
}

/// One chat message in a conversation with a friend.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub from_me: bool,
    /// Server time (Unix seconds).
    pub timestamp: u32,
    /// Server ordinal within the conversation (0 when unknown).
    pub ordinal: u32,
    pub text: String,
}

/// A conversation with one friend.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatThread {
    pub friend_id: u64,
    pub messages: Vec<ChatMessage>,
    pub unread: u32,
    /// True once the recent history was loaded from Steam.
    pub loaded: bool,
}

/// A friend who is typing a chat message right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTyping {
    pub friend_id: u64,
    /// Unix time when the typing indicator goes away (Unix seconds).
    pub until_unix: u32,
}

/// One member of a group chat.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupMember {
    pub steam_id: u64,
    pub name: String,
    pub presence: FriendPresence,
    pub game_name: String,
}

/// One message in a group chat.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupChatMessage {
    pub from_me: bool,
    /// SteamID64 of the sender.
    pub sender_id: u64,
    pub sender_name: String,
    pub timestamp: u32,
    pub ordinal: u32,
    pub text: String,
}

/// One Steam group chat (a chat room group with a text channel).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GroupChat {
    pub id: u64,
    pub name: String,
    /// The default text channel of the group.
    pub chat_id: u64,
    pub members: Vec<GroupMember>,
    pub messages: Vec<GroupChatMessage>,
    pub unread: u32,
    /// True once the recent message history was loaded.
    pub loaded: bool,
}

/// The whole friends and chat view as the backend sees it at one moment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FriendsSnapshot {
    /// All friends, online ones first, then by name.
    pub friends: Vec<Friend>,
    /// Friends who are typing a message right now.
    pub typing: Vec<ChatTyping>,
    /// Threads with loaded messages, one per conversation opened so far.
    pub threads: Vec<ChatThread>,
    /// The friend whose conversation is open (0 when none).
    pub open_friend: u64,
    /// Total unread messages over all conversations.
    pub unread_total: u32,
    /// True once Steam sent the friends list.
    pub loaded: bool,
    /// Blocked (ignored) friends. They stay blocked on Steam.
    pub blocked: Vec<BlockedFriend>,
    /// Group chats with loaded messages or unread messages.
    pub groups: Vec<GroupChat>,
    /// The group chat whose conversation is open (0 when none).
    pub open_group: u64,
}

/// What kind of event a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    FriendOnline,
    Achievement,
    DownloadDone,
    GameUpdate,
    ChatMessage,
    GroupMessage,
}

/// One entry in the in-app notification list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: u64,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub time_unix: u32,
    pub read: bool,
}

/// One local screenshot of a game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Screenshot {
    /// Full path of the image file.
    pub path: String,
    pub file_name: String,
    /// Unix time the file was made, 0 when unknown.
    pub taken_unix: u64,
    pub size_bytes: u64,
    /// "RustySteam" or "Steam".
    pub source: String,
}

// -- cloud saves -------------------------------------------------------------

/// How one save file stands against Steam Cloud.
#[derive(Debug, Clone, PartialEq)]
pub enum CloudFileState {
    /// Local and cloud are the same.
    Synced,
    /// Local file is newer or new: it goes up on sync.
    Upload,
    /// Cloud file is newer or new: it comes down on sync.
    Download,
    /// The local file was deleted: the cloud copy goes away on sync.
    DeleteRemote,
    /// The cloud file was deleted: the local copy goes away on sync.
    DeleteLocal,
    /// Both sides changed: the user picks which copy wins.
    Conflict,
    /// The last sync of this file failed.
    Failed(String),
}

impl CloudFileState {
    pub fn label(&self) -> &'static str {
        match self {
            CloudFileState::Synced => "Synced",
            CloudFileState::Upload => "Upload",
            CloudFileState::Download => "Download",
            CloudFileState::DeleteRemote => "Delete in cloud",
            CloudFileState::DeleteLocal => "Delete locally",
            CloudFileState::Conflict => "Conflict",
            CloudFileState::Failed(_) => "Failed",
        }
    }

    pub fn is_conflict(&self) -> bool {
        matches!(self, CloudFileState::Conflict)
    }
}

/// What to do with one cloud save file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudFileAction {
    /// Send the local copy to Steam Cloud.
    Upload,
    /// Write the cloud copy to the local save folder.
    Download,
    /// Remove the copy in Steam Cloud.
    DeleteRemote,
}

/// One save file in the per-game Cloud saves settings.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudFile {
    /// Name relative to the game's save folder, with `/` separators.
    pub name: String,
    /// The name Steam Cloud uses (with `%Root%` prefix), needed for sync actions.
    pub raw_name: String,
    pub local_size: u64,
    pub remote_size: u64,
    /// Local modification time (Unix seconds), 0 when no local file.
    pub local_modified: u64,
    /// Cloud modification time (Unix seconds), 0 when no cloud file.
    pub remote_modified: u64,
    pub state: CloudFileState,
}

/// What the cloud sync of one game is doing right now.
#[derive(Debug, Clone, PartialEq)]
pub enum CloudPhase {
    Loading,
    Ready,
    Syncing,
    Done { uploaded: u32, downloaded: u32, deleted: u32 },
    Failed(String),
}

impl CloudPhase {
    pub fn is_busy(&self) -> bool {
        matches!(self, CloudPhase::Loading | CloudPhase::Syncing)
    }
}

/// Which copy wins when a save file changed on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictChoice {
    /// Keep the file with the newer modification time.
    #[default]
    KeepNewest,
    /// Overwrite the cloud copy with the local one.
    KeepLocal,
    /// Overwrite the local copy with the cloud one.
    KeepRemote,
}

impl ConflictChoice {
    pub fn label(self) -> &'static str {
        match self {
            ConflictChoice::KeepNewest => "Keep newest",
            ConflictChoice::KeepLocal => "Keep local files",
            ConflictChoice::KeepRemote => "Keep cloud files",
        }
    }
}

/// The Cloud saves screen state for the one game currently inspected.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudSnapshot {
    pub app_id: AppId,
    pub app_name: String,
    /// True when the game has Steam Cloud saves configured.
    pub enabled: bool,
    /// Short explanation shown when there is nothing to sync (or a hint).
    pub note: String,
    /// Folders the save files live in, for the details line.
    pub folders: Vec<String>,
    pub files: Vec<CloudFile>,
    pub phase: CloudPhase,
    /// Last sync time (Unix seconds), 0 when never synced.
    pub last_sync_unix: u64,
}

impl CloudSnapshot {
    pub fn conflicts(&self) -> usize {
        self.files.iter().filter(|file| file.state.is_conflict()).count()
    }

    pub fn pending(&self) -> usize {
        self.files.iter().filter(|file| !matches!(file.state, CloudFileState::Synced)).count()
    }
}

// -- achievements ------------------------------------------------------------

/// One achievement of a game, with the account's unlock state.
#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    /// Steam's API name, e.g. `ACH_WIN_ONE_GAME`.
    pub internal_name: String,
    /// Name shown to the user (localized by Steam when available).
    pub name: String,
    /// Short description shown under the name; empty when Steam has none.
    pub description: String,
    /// Steam hides the details until the achievement is unlocked.
    pub hidden: bool,
    /// Steam no longer hands out this achievement, so it cannot be unlocked.
    pub archived: bool,
    pub group_id: u32,
    /// Share of all players that unlocked it (0..100), when Steam sent it.
    pub global_percent: Option<f32>,
    pub unlocked: bool,
    /// Unix time of the unlock, 0 when locked or unknown.
    pub unlock_time: u64,
    /// Local cached icon file (unlocked look), when downloaded.
    pub icon_path: Option<String>,
    /// Local cached icon file (locked look), when downloaded.
    pub icon_gray_path: Option<String>,
    /// Where the two icons live on Steam's image CDN.
    pub icon_url: Option<String>,
    pub icon_gray_url: Option<String>,
}

/// The achievements of one game as the backend sees them now.
#[derive(Debug, Clone, PartialEq)]
pub struct AchievementsSnapshot {
    pub app_id: AppId,
    /// A fresh list is being read from Steam right now.
    pub loading: bool,
    /// Why the last read failed; the old list (if any) stays visible.
    pub error: Option<String>,
    pub achievements: Vec<Achievement>,
    /// Unix time of the last successful read, 0 when never read.
    pub updated_unix: u64,
}

impl AchievementsSnapshot {
    pub fn total(&self) -> usize {
        self.achievements.len()
    }

    pub fn unlocked(&self) -> usize {
        self.achievements.iter().filter(|achievement| achievement.unlocked).count()
    }

    /// Unlocked achievements, newest unlock first.
    pub fn recent(&self, limit: usize) -> Vec<&Achievement> {
        let mut list: Vec<&Achievement> = self.achievements.iter().filter(|achievement| achievement.unlocked).collect();
        list.sort_by(|a, b| {
            b.unlock_time
                .cmp(&a.unlock_time)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list.truncate(limit);
        list
    }
}
