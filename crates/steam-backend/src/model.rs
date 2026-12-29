use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const MB: f64 = 1024.0 * 1024.0;

pub fn mb_to_bytes(mb: f32) -> u64 {
    (mb.max(0.0) as f64 * MB) as u64
}

pub fn bytes_as_mb(bytes: u64) -> f32 {
    (bytes as f64 / MB) as f32
}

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

#[derive(Debug, Clone, PartialEq)]
pub enum InstallStatus {
    NotInstalled,

    Queued,
    Installing { progress: Progress },

    Verifying { progress: Progress },

    Updating { progress: Progress },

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

    pub kind: String,
    pub developer: String,
    pub genre: String,
    pub description: String,
    pub size_mb: f32,
    pub size_label: String,

    pub playtime: String,

    pub last_played: String,

    pub last_played_unix: u64,

    pub playtime_minutes: i32,

    pub installed_unix: u64,
    pub depots: Vec<DepotInfo>,

    pub depots_intro: Option<String>,

    pub cover_path: Option<String>,

    pub hero_path: Option<String>,

    pub launch_options: String,
    pub status: InstallStatus,
}

impl Game {
    pub fn is_playing(&self) -> bool {
        self.status == InstallStatus::Running
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct CompletedItem {
    pub title: String,
    pub size_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpeedLimit(u32);

impl SpeedLimit {

    pub const MAX_MBPS: u32 = 100;

    pub const UNLIMITED: Self = Self(0);

    pub const fn from_mbps(mbps: u32) -> Self {
        if mbps > Self::MAX_MBPS {
            Self(Self::MAX_MBPS)
        } else {
            Self(mbps)
        }
    }

    pub const fn mbps(self) -> u32 {
        self.0
    }

    pub fn label(self) -> String {
        if self.0 == 0 {
            "Unlimited".to_string()
        } else {
            format!("{} MB/s", self.0)
        }
    }

    pub fn bytes_per_sec(self) -> Option<u64> {
        if self.0 == 0 {
            None
        } else {
            Some(mb_to_bytes(self.0 as f32))
        }
    }
}

impl Serialize for SpeedLimit {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0)
    }
}

impl<'de> Deserialize<'de> for SpeedLimit {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SpeedVisitor;

        impl<'de> serde::de::Visitor<'de> for SpeedVisitor {
            type Value = SpeedLimit;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a speed in MB/s or an old saved speed name")
            }

            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(SpeedLimit::from_mbps(value.min(u32::MAX as u64) as u32))
            }

            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
                let value = value.clamp(0, SpeedLimit::MAX_MBPS as i64) as u32;
                Ok(SpeedLimit::from_mbps(value))
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {

                let speed = match value.trim().to_ascii_lowercase().as_str() {
                    "unlimited" | "none" | "" => 0,
                    "ten" => 10,
                    "five" => 5,
                    other => other
                        .trim_end_matches("mb/s")
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| E::custom(format!("unknown speed limit: {value}")))?,
                };
                Ok(SpeedLimit::from_mbps(speed))
            }
        }

        deserializer.deserialize_any(SpeedVisitor)
    }
}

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
            limit: SpeedLimit::from_mbps(10),
        }
    }
}

impl SpeedSchedule {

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

    pub fn active_now(&self) -> bool {
        self.applies_at(current_local_hour())
    }

    pub fn label(&self) -> String {
        format!(
            "{:02}:00 to {:02}:00 · {}",
            self.start_hour.min(23),
            self.end_hour.min(24),
            self.limit.label()
        )
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct LibrarySnapshot {
    pub games: Vec<Game>,

    pub updates: Vec<AppId>,

    pub queue: Vec<AppId>,
    pub completed: Vec<CompletedItem>,
    pub install_dir: String,

    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,

    pub disk_label: String,
}

pub const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;

pub fn steam_id_from_account(account_id: u32) -> u64 {
    STEAM_ID_BASE + account_id as u64
}

pub fn account_id_from_steam_id(steam_id: u64) -> u32 {
    (steam_id & 0xFFFF_FFFF) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerPresence {
    #[default]
    Online,
    Away,
    DoNotDisturb,
    Invisible,
}

impl PlayerPresence {
    pub const ALL: [PlayerPresence; 4] = [
        PlayerPresence::Online,
        PlayerPresence::Away,
        PlayerPresence::DoNotDisturb,
        PlayerPresence::Invisible,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PlayerPresence::Online => "Online",
            PlayerPresence::Away => "Away",
            PlayerPresence::DoNotDisturb => "Do not disturb",
            PlayerPresence::Invisible => "Invisible",
        }
    }

    pub fn steam_state(self) -> u32 {
        match self {
            PlayerPresence::Online => 1,
            PlayerPresence::DoNotDisturb => 2,
            PlayerPresence::Away => 3,
            PlayerPresence::Invisible => 7,
        }
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct Friend {
    pub steam_id: u64,
    pub account_id: u32,
    pub name: String,
    pub presence: FriendPresence,

    pub game_name: String,

    pub playing_app: Option<AppId>,

    pub last_seen_unix: u32,

    pub rich_presence: Vec<(String, String)>,

    pub server: String,

    pub avatar_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockedFriend {
    pub steam_id: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileGame {
    pub app_id: u32,
    pub name: String,

    pub playtime_minutes: u32,
    pub icon_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FriendProfile {
    pub friend_id: u64,
    pub name: String,
    pub avatar_url: String,

    pub online_state: String,

    pub status_message: String,

    pub privacy: String,
    pub member_since: String,
    pub location: String,

    pub games: Vec<ProfileGame>,
    pub game_count: u32,

    pub total_minutes: u32,

    pub note: String,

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

#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub from_me: bool,

    pub timestamp: u32,

    pub ordinal: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatThread {
    pub friend_id: u64,
    pub messages: Vec<ChatMessage>,
    pub unread: u32,

    pub loaded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTyping {
    pub friend_id: u64,

    pub until_unix: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupMember {
    pub steam_id: u64,
    pub name: String,
    pub presence: FriendPresence,
    pub game_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupChatMessage {
    pub from_me: bool,

    pub sender_id: u64,
    pub sender_name: String,
    pub timestamp: u32,
    pub ordinal: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GroupChat {
    pub id: u64,
    pub name: String,

    pub chat_id: u64,
    pub members: Vec<GroupMember>,
    pub messages: Vec<GroupChatMessage>,
    pub unread: u32,

    pub loaded: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FriendsSnapshot {

    pub friends: Vec<Friend>,

    pub my_avatar_url: String,

    pub typing: Vec<ChatTyping>,

    pub threads: Vec<ChatThread>,

    pub open_friend: u64,

    pub unread_total: u32,

    pub loaded: bool,

    pub blocked: Vec<BlockedFriend>,

    pub groups: Vec<GroupChat>,

    pub open_group: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    FriendOnline,
    Achievement,
    DownloadDone,
    GameUpdate,
    ChatMessage,
    GroupMessage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: u64,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub time_unix: u32,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Screenshot {

    pub path: String,
    pub file_name: String,

    pub taken_unix: u64,
    pub size_bytes: u64,

    pub source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudFileState {

    Synced,

    Upload,

    Download,

    DeleteRemote,

    DeleteLocal,

    Conflict,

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudFileAction {

    Upload,

    Download,

    DeleteRemote,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CloudFile {

    pub name: String,

    pub raw_name: String,
    pub local_size: u64,
    pub remote_size: u64,

    pub local_modified: u64,

    pub remote_modified: u64,
    pub state: CloudFileState,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictChoice {

    #[default]
    KeepNewest,

    KeepLocal,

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

#[derive(Debug, Clone, PartialEq)]
pub struct CloudSnapshot {
    pub app_id: AppId,
    pub app_name: String,

    pub enabled: bool,

    pub note: String,

    pub folders: Vec<String>,
    pub files: Vec<CloudFile>,
    pub phase: CloudPhase,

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

#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {

    pub internal_name: String,

    pub name: String,

    pub description: String,

    pub hidden: bool,

    pub archived: bool,
    pub group_id: u32,

    pub global_percent: Option<f32>,
    pub unlocked: bool,

    pub unlock_time: u64,

    pub icon_path: Option<String>,

    pub icon_gray_path: Option<String>,

    pub icon_url: Option<String>,
    pub icon_gray_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AchievementsSnapshot {
    pub app_id: AppId,

    pub loading: bool,

    pub error: Option<String>,
    pub achievements: Vec<Achievement>,

    pub updated_unix: u64,
}

impl AchievementsSnapshot {
    pub fn total(&self) -> usize {
        self.achievements.len()
    }

    pub fn unlocked(&self) -> usize {
        self.achievements.iter().filter(|achievement| achievement.unlocked).count()
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_limit_reads_numbers_and_old_saved_names() {
        assert_eq!(serde_json::from_str::<SpeedLimit>("0").unwrap(), SpeedLimit::UNLIMITED);
        assert_eq!(serde_json::from_str::<SpeedLimit>("25").unwrap().mbps(), 25);
        assert_eq!(serde_json::from_str::<SpeedLimit>("\"Five\"").unwrap().mbps(), 5);
        assert_eq!(serde_json::from_str::<SpeedLimit>("\"Ten\"").unwrap().mbps(), 10);
        assert_eq!(serde_json::from_str::<SpeedLimit>("\"Unlimited\"").unwrap(), SpeedLimit::UNLIMITED);
        assert!(serde_json::from_str::<SpeedLimit>("\"fast\"").is_err());
    }

    #[test]
    fn speed_limit_clamps_and_labels() {
        assert_eq!(SpeedLimit::from_mbps(500).mbps(), SpeedLimit::MAX_MBPS);
        assert_eq!(SpeedLimit::UNLIMITED.label(), "Unlimited");
        assert_eq!(SpeedLimit::from_mbps(7).label(), "7 MB/s");
        assert_eq!(SpeedLimit::UNLIMITED.bytes_per_sec(), None);
        assert_eq!(SpeedLimit::from_mbps(5).bytes_per_sec(), Some(5 * 1024 * 1024));
        assert_eq!(serde_json::to_string(&SpeedLimit::from_mbps(12)).unwrap(), "12");
    }

    #[test]
    fn player_presence_maps_to_steam_persona_states() {
        assert_eq!(PlayerPresence::Online.steam_state(), 1);
        assert_eq!(PlayerPresence::DoNotDisturb.steam_state(), 2);
        assert_eq!(PlayerPresence::Away.steam_state(), 3);
        assert_eq!(PlayerPresence::Invisible.steam_state(), 7);
        assert_eq!(PlayerPresence::default(), PlayerPresence::Online);
    }
}
