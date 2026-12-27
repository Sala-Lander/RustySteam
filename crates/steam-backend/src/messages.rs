//! The protocol between the UI and the backend: what the UI can ask for
//! ([`Command`]) and what the backend reports back ([`Event`]).

use crate::model::{Account, AppId, CloudFileAction, ConflictChoice, LibrarySnapshot, SpeedLimit, SpeedSchedule};

/// A request from the UI. The backend answers with zero or more [`Event`]s.
#[derive(Debug, Clone)]
pub enum Command {
    /// Start signing in with an account name and password. `remember` asks
    /// the backend to save the session token for the next launch.
    Login { account: String, password: String, remember: bool },
    /// Start signing in by showing a QR code to scan with the Steam mobile
    /// app, instead of typing an account name and password. The backend
    /// answers with `Event::LoginQrCode` as soon as it has one to show, and
    /// again whenever Steam rotates it before it is scanned.
    LoginWithQr,
    /// Send the Steam Guard code the user typed.
    SubmitGuard { code: String },
    /// Abandon the sign-in that is waiting for a Steam Guard code.
    CancelLogin,
    /// Sign the account out.
    SignOut,
    /// Turn "Remember session" on (save the token now) or off (forget it).
    SetRememberSession(bool),
    /// Ask the backend for the store details of a game (developer, genre,
    /// description); the answer arrives as a new library snapshot.
    RequestDetails { app_id: AppId },
    /// Install a game (starts the download, or queues it behind another).
    Install { app_id: AppId },
    PauseToggle { app_id: AppId },
    PauseAllToggle,
    /// Cancel an active download or remove a queued game.
    CancelDownload { app_id: AppId },
    Uninstall { app_id: AppId },
    /// Check the files of an installed game and download broken or
    /// missing files again.
    Verify { app_id: AppId },
    /// Download the newer build of an installed game that Steam has.
    Update { app_id: AppId },
    /// Save the extra launch arguments of one game.
    SetLaunchOptions { app_id: AppId, text: String },
    Launch { app_id: AppId },
    Stop { app_id: AppId },
    /// Move a queued download one place up or down in the queue.
    QueueMoveUp { app_id: AppId },
    QueueMoveDown { app_id: AppId },
    SetSpeedLimit(SpeedLimit),
    /// Lower the download speed limit during a time window.
    SetSpeedSchedule(SpeedSchedule),
    SetInstallDir(String),
    /// Hide the window to the tray instead of closing it.
    SetMinimizeToTray { enabled: bool },
    /// Open RustySteam automatically when the user signs in to Windows.
    SetAutostart { enabled: bool },
    /// Turn developer mode on or off. Achievement changes (unlock / lock)
    /// are only accepted while it is on.
    SetDeveloperMode { enabled: bool },
    /// Remove downloaded cover art and store details from the cache.
    ClearCache,
    // -- friends and chat --
    /// Open the conversation with a friend: loads the recent messages from
    /// Steam and marks them as read.
    ChatOpen { friend_id: u64 },
    /// Send a chat message to a friend.
    ChatSend { friend_id: u64, text: String },
    /// Load the Steam profile of a friend (avatar, status, games, hours).
    FriendProfile { friend_id: u64 },
    /// Block a friend on Steam. Blocked friends cannot send messages.
    FriendBlock { friend_id: u64 },
    /// Remove a block from a friend.
    FriendUnblock { friend_id: u64 },
    // -- group chat --
    /// Load the account's group chats.
    GroupList,
    /// Make a new group chat and invite these friends into it.
    GroupCreate { name: String, friends: Vec<u64> },
    /// Open a group chat: join it, load its members and recent messages.
    GroupOpen { group_id: u64 },
    /// Send a message in a group chat.
    GroupSend { group_id: u64, text: String },
    /// Invite a friend into a group chat.
    GroupInvite { group_id: u64, friend_id: u64 },
    /// Leave a group chat.
    GroupLeave { group_id: u64 },
    // -- notifications --
    /// Mark every notification as read.
    NotificationsMarkRead,
    /// Remove one notification (`id`) or all of them (`None`).
    NotificationsClear { id: Option<u64> },
    // -- screenshots --
    /// List the local screenshots of a game.
    ScreenshotsList { app_id: AppId },
    // -- cloud saves --
    /// Look at the Steam Cloud saves of one game (config, local files, cloud
    /// files) and report what a sync would do.
    CloudInspect { app_id: AppId },
    /// Sync the Steam Cloud saves of one game. `conflicts` decides which
    /// copy wins when a file changed on both sides.
    CloudSync { app_id: AppId, conflicts: ConflictChoice },
    /// Sync only one save file: upload it, download it, or delete the
    /// cloud copy. `name` is the raw cloud name (`CloudFile::raw_name`).
    CloudSyncFile { app_id: AppId, name: String, action: CloudFileAction },
    // -- achievements --
    /// Read the achievements of one game (and the account's unlocks) from
    /// Steam.
    AchievementsLoad { app_id: AppId },
    /// Unlock or lock one achievement and save that change to Steam.
    AchievementSet { app_id: AppId, internal_name: String, unlocked: bool },
    // -- official Steam client --
    /// Check whether an installed game ships the Steam client library
    /// (`steam_api64.dll` / `steam_api.dll`); the answer is `Event::SteamLink`.
    SteamLinkCheck { app_id: AppId },
    /// Ask the official Steam client on this PC to start a game.
    LaunchViaSteam { app_id: AppId },
    // -- native Store --
    /// Load the featured Store categories (specials, top sellers, ...).
    StoreFeatured,
    /// Search the Store for a term.
    StoreSearch { query: String },
    /// Load the next page of a Store search, starting at `start`.
    StoreSearchMore { query: String, start: usize },
    /// Load the detailed native Store page of one app.
    StoreDetails { app_id: u32 },
    /// Load the latest news and patch notes of one app.
    StoreNews { app_id: u32 },
    /// Load the review score and top reviews of one app.
    StoreReviews { app_id: u32 },
    /// Browse the Store by genre, tag or category, starting at `start`.
    StoreBrowse { filter: steam_store::StoreBrowseBy, start: usize },
    /// Load \"More like this\" games of one app.
    StoreMoreLike { app_id: u32 },
    /// Load the Steam Community guides of one app.
    StoreGuides { app_id: u32 },
    /// Download (or take from the cache) one Store image; the answer is
    /// `Event::Store(StoreEvent::Image)`.
    StoreImage { url: String },
    /// Load the wishlist of the signed-in account.
    StoreWishlistLoad,
    /// Add one app to the wishlist.
    StoreWishlistAdd { app_id: u32 },
    /// Remove one app from the wishlist.
    StoreWishlistRemove { app_id: u32 },
    /// Load Store cards (name, image, price) for more wishlist games.
    StoreWishlistMore { app_ids: Vec<u32> },
    /// Add the free licence of one app to the account.
    StoreClaimFree { app_id: u32 },
    /// Activate a Steam product key (CD key) on the account.
    StoreRegisterKey { key: String },
    // -- Steam Workshop --
    /// Load the first page of the Workshop of one game (sorted list, or
    /// search results when `search` is not empty).
    WorkshopBrowse { app_id: AppId, sort: steam_workshop::WorkshopSort, search: String },
    /// Load a later page of the same Workshop list.
    WorkshopMore { app_id: AppId, sort: steam_workshop::WorkshopSort, search: String, page: u32 },
    /// Load the account's subscribed Workshop items for one game.
    WorkshopSubscribed { app_id: AppId },
    /// Load the installed Workshop items of one game from its record.
    WorkshopInstalled { app_id: AppId },
    /// Details of some Workshop items (refresh after a change).
    WorkshopDetails { ids: Vec<u64> },
    /// Subscribe to one Workshop item.
    WorkshopSubscribe { app_id: AppId, item_id: u64 },
    /// Remove one Workshop item from the subscriptions.
    WorkshopUnsubscribe { app_id: AppId, item_id: u64 },
    /// Download (or update) one Workshop item into the game's library folder.
    WorkshopDownload { app_id: AppId, item_id: u64 },
    /// Pause the running Workshop download. The files stay on disk.
    WorkshopPauseDownload,
    /// Continue a paused Workshop download.
    WorkshopResumeDownload,
    /// Cancel the running Workshop download.
    WorkshopCancelDownload,
    /// Remove an installed Workshop item from disk and from the record.
    WorkshopRemove { app_id: AppId, item_id: u64 },
    /// Load the comments of one Workshop item.
    WorkshopComments { item_id: u64 },
    /// Post a comment on one Workshop item.
    WorkshopPostComment { item_id: u64, text: String },
    /// Vote up (or take the vote back) on one Workshop item.
    WorkshopVote { item_id: u64, vote_up: bool },
    /// Subscribe to all items of a Workshop collection.
    WorkshopCollectionSubscribe { app_id: AppId, item_id: u64 },
}

/// Whether the backend has a working connection to Steam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// The startup connection attempt is still running.
    Connecting,
    Online,
    Offline,
}

/// A step in the sign-in flow, shown in the connecting checklist.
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

/// What Steam asks the user to do to finish signing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardPrompt {
    Code { kind: GuardKind, hint: Option<String> },
    AppConfirm { hint: Option<String> },
    EmailConfirm { hint: Option<String> },
}

/// Which kind of problem stopped a sign-in attempt. The `message` on the
/// event is always a friendly English text ready for the UI.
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

/// An update from the backend.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The startup connection attempt changed state.
    Connection(ConnectionState),
    /// The sign-in flow reached another step.
    LoginStep(LoginStep),
    /// A QR code to scan with the Steam mobile app, as a URL ready to encode
    /// into a QR image. Sent once at the start of `Command::LoginWithQr` and
    /// again whenever Steam rotates the code before it is scanned - the
    /// login screen must redraw the image each time this arrives.
    LoginQrCode { url: String },
    /// Steam wants a Steam Guard code or confirmation.
    Guard(GuardPrompt),
    /// Signing in finished. `remember` says whether the session token was
    /// saved for the next launch.
    LoggedIn { account: Account, remember: bool },
    /// Signing in failed; `message` is ready to show to the user.
    LoginFailed { kind: LoginErrorKind, message: String },
    /// A saved session was found at startup; the backend is signing in with
    /// its token. The login screen shows the connecting view.
    ResumingSession,
    /// Saving or clearing the saved session failed; the switch went back.
    SessionSaveFailed,
    /// The whole library changed (new game, progress, status, install dir).
    Library(LibrarySnapshot),
    DownloadStarted { app_id: AppId },
    /// The download was put in the queue behind another one.
    Queued { app_id: AppId },
    /// The install or download failed; `message` is ready to show to the user.
    DownloadFailed { app_id: AppId, message: String },
    DownloadCompleted { app_id: AppId },
    /// An active download was cancelled (`was_active`) or a queued game was
    /// removed from the queue.
    DownloadCancelled { app_id: AppId, was_active: bool },
    Uninstalled { app_id: AppId },
    /// The game was not uninstalled; `message` says why and is ready to
    /// show to the user.
    UninstallFailed { app_id: AppId, message: String },
    /// A file check finished. `failed` is set when it stopped with an
    /// error or was cancelled.
    Verified { app_id: AppId, failed: Option<String> },
    /// An update finished. `failed` is set when it stopped with an error
    /// or was cancelled; the game then stays at its old build.
    UpdateEnded { app_id: AppId, failed: Option<String> },
    /// The downloaded cover art and store details were removed.
    CacheCleared { bytes: u64 },
    /// The autostart entry in the Windows registry could not be changed.
    AutostartFailed { message: String },
    /// A launch finished starting: the game is now running.
    Launched { app_id: AppId },
    /// The game could not start; `message` is ready to show to the user.
    LaunchFailed { app_id: AppId, message: String },
    /// The game exited or was stopped.
    Stopped { app_id: AppId },
    InstallDirChanged,
    SignedOut,
    /// The friends list, presence and chat threads changed.
    Friends(crate::model::FriendsSnapshot),
    /// A chat action failed (`message` is ready to show to the user).
    ChatFailed { friend_id: u64, message: String },
    /// A friend profile was loaded (or failed; see `error`).
    Profile(Box<crate::model::FriendProfile>),
    /// A block or unblock finished; `failed` says why it did not.
    Blocked { friend_id: u64, blocked: bool, failed: Option<String> },
    /// A group chat action failed (`message` is ready to show to the user).
    GroupFailed { group_id: Option<u64>, message: String },
    /// The in-app notification list changed.
    Notifications(Vec<crate::model::Notification>),
    /// The local screenshots of one game.
    Screenshots { app_id: AppId, items: Vec<crate::model::Screenshot> },
    /// The cloud-save state of the inspected game changed.
    Cloud(crate::model::CloudSnapshot),
    /// The achievements of a game were read (or a read started or failed).
    Achievements(crate::model::AchievementsSnapshot),
    /// One achievement change was saved to Steam, or failed with a message.
    AchievementSet {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        failed: Option<String>,
    },
    /// Whether the installed game depends on the official Steam client.
    SteamLink { app_id: AppId, steamworks: bool },
    /// The official Steam client was asked to start the game, or that failed
    /// with a message ready for the user.
    SteamLaunch { app_id: AppId, failed: Option<String> },
    /// Store data, images, wishlist updates, free licences or key activation.
    Store(steam_store::StoreEvent),
    /// Workshop lists, subscriptions, downloads and installed items.
    Workshop(steam_workshop::WorkshopEvent),
}
