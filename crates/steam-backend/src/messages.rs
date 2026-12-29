use crate::model::{
    Account, AppId, CloudFileAction, ConflictChoice, LibrarySnapshot, PlayerPresence, SpeedLimit, SpeedSchedule,
};

pub const READ_ONLY_MESSAGE: &str =
    "Read-only mode is on. Turn it off in Settings to change your Steam account.";

#[derive(Debug, Clone)]
pub enum Command {

    Login { account: String, password: String, remember: bool },

    LoginQr { remember: bool },

    QrRemember(bool),

    SubmitGuard { code: String },

    CancelLogin,

    SignOut,

    SetRememberSession(bool),

    RequestDetails { app_id: AppId },

    RequestArt { app_ids: Vec<AppId> },

    Install { app_id: AppId },
    PauseToggle { app_id: AppId },
    PauseAllToggle,

    CancelDownload { app_id: AppId },
    Uninstall { app_id: AppId },

    Verify { app_id: AppId },

    Update { app_id: AppId },

    SetLaunchOptions { app_id: AppId, text: String },
    Launch { app_id: AppId },
    Stop { app_id: AppId },

    QueueMoveUp { app_id: AppId },
    QueueMoveDown { app_id: AppId },
    SetSpeedLimit(SpeedLimit),

    SetPresence(PlayerPresence),

    SetSpeedSchedule(SpeedSchedule),

    SetAccent(String),

    SetStoreCountry(String),
    SetInstallDir(String),

    SetMinimizeToTray { enabled: bool },

    SetAutostart { enabled: bool },

    SetDeveloperMode { enabled: bool },

    SetReadOnly { enabled: bool },

    SetCmNetwork { proxy: String, direct_cidrs: String },

    ClearCache,

    ChatOpen { friend_id: u64 },

    ChatSend { friend_id: u64, text: String },

    FriendProfile { friend_id: u64 },

    FriendBlock { friend_id: u64 },

    FriendUnblock { friend_id: u64 },

    GroupList,

    GroupCreate { name: String, friends: Vec<u64> },

    GroupOpen { group_id: u64 },

    GroupSend { group_id: u64, text: String },

    GroupInvite { group_id: u64, friend_id: u64 },

    GroupLeave { group_id: u64 },

    NotificationsMarkRead,

    NotificationsClear { id: Option<u64> },

    ScreenshotsList { app_id: AppId },

    ScreenshotsOverview,

    CloudInspect { app_id: AppId },

    CloudSync { app_id: AppId, conflicts: ConflictChoice },

    CloudSyncFile { app_id: AppId, name: String, action: CloudFileAction },

    AchievementsLoad { app_id: AppId },

    AchievementSet { app_id: AppId, internal_name: String, unlocked: bool },

    SteamLinkCheck { app_id: AppId },

    LaunchViaSteam { app_id: AppId },

    StoreFeatured,

    StoreSearch { query: String },

    StoreSearchMore { query: String, start: usize },

    StoreDetails { app_id: u32 },

    StoreNews { app_id: u32 },

    StoreReviews { app_id: u32 },

    StoreBrowse { filter: steam_store::StoreBrowseBy, start: usize },

    StoreMoreLike { app_id: u32 },

    StoreGuides { app_id: u32 },

    StoreImage { url: String },

    StoreWishlistLoad,

    StoreWishlistAdd { app_id: u32 },

    StoreWishlistRemove { app_id: u32 },

    StoreWishlistMore { app_ids: Vec<u32> },

    StoreClaimFree { app_id: u32 },

    StoreRegisterKey { key: String },

    WorkshopBrowse { app_id: AppId, sort: steam_workshop::WorkshopSort, search: String },

    WorkshopMore { app_id: AppId, sort: steam_workshop::WorkshopSort, search: String, page: u32 },

    WorkshopSubscribed { app_id: AppId },

    WorkshopInstalled { app_id: AppId },

    WorkshopDetails { ids: Vec<u64> },

    WorkshopSubscribe { app_id: AppId, item_id: u64 },

    WorkshopUnsubscribe { app_id: AppId, item_id: u64 },

    WorkshopDownload { app_id: AppId, item_id: u64 },

    WorkshopPauseDownload,

    WorkshopResumeDownload,

    WorkshopCancelDownload,

    WorkshopRemove { app_id: AppId, item_id: u64 },

    WorkshopComments { item_id: u64 },

    WorkshopPostComment { item_id: u64, text: String },

    WorkshopVote { item_id: u64, vote_up: bool },

    WorkshopCollectionSubscribe { app_id: AppId, item_id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {

    Connecting,
    Online,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStep {
    CheckingAccount,
    CheckingGuard,
    LoadingLibrary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardKind {
    DeviceCode,
    EmailCode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardPrompt {
    Code { kind: GuardKind, hint: Option<String> },
    AppConfirm { hint: Option<String> },
    EmailConfirm { hint: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginErrorKind {
    Credentials,
    GuardCode,
    Expired,
    Rejected,
    Network,
    Timeout,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {

    Connection(ConnectionState),

    ConnectionError { message: String },

    ConnectionSettingsSaved,

    ConnectionSettingsFailed { message: String },

    LoginStep(LoginStep),

    Guard(GuardPrompt),

    LoginQr { url: String },

    LoginQrFailed { message: String },

    LoggedIn { account: Account, remember: bool },

    LoginFailed { kind: LoginErrorKind, message: String },

    ResumingSession,

    SessionSaveFailed,

    Library(LibrarySnapshot),
    InstallProgress {
        app_id: AppId,
        bytes_done: u64,
        bytes_total: u64,
        bytes_per_sec: u64,
    },
    DownloadStarted { app_id: AppId },

    Queued { app_id: AppId },

    DownloadFailed { app_id: AppId, message: String },
    DownloadCompleted { app_id: AppId },

    DownloadCancelled { app_id: AppId, was_active: bool },
    Uninstalled { app_id: AppId },

    UninstallFailed { app_id: AppId, message: String },

    Verified { app_id: AppId, failed: Option<String> },

    UpdateEnded { app_id: AppId, failed: Option<String> },

    CacheCleared { bytes: u64 },

    AutostartFailed { message: String },

    Launched { app_id: AppId },

    LaunchFailed { app_id: AppId, message: String },

    Stopped { app_id: AppId },
    InstallDirChanged,

    InstallDirFailed { message: String },
    SignedOut,

    Friends(crate::model::FriendsSnapshot),

    ChatFailed { friend_id: u64, message: String },

    Profile(Box<crate::model::FriendProfile>),

    Blocked { friend_id: u64, blocked: bool, failed: Option<String> },

    GroupFailed { group_id: Option<u64>, message: String },

    Notifications(Vec<crate::model::Notification>),

    Screenshots { app_id: AppId, items: Vec<crate::model::Screenshot> },

    ScreenshotsOverview(Vec<(AppId, Vec<crate::model::Screenshot>)>),

    Cloud(crate::model::CloudSnapshot),

    Achievements(crate::model::AchievementsSnapshot),

    AchievementSet {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        failed: Option<String>,
    },

    SteamLink { app_id: AppId, steamworks: bool },

    SteamLaunch { app_id: AppId, failed: Option<String> },

    Store(steam_store::StoreEvent),

    StoreCountryChanged { country: String },

    Workshop(steam_workshop::WorkshopEvent),
}
