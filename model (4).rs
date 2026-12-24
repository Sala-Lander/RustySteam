//! Workshop items and local install records shared with the UI.

/// How the Workshop browser orders items (`EPublishedFileQueryType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkshopSort {
    /// Popular this week.
    #[default]
    Trend,
    /// Most subscribed items.
    MostSubscribed,
    /// Newest items first.
    Recent,
    /// Items that match a search text.
    TextSearch,
}

impl WorkshopSort {
    /// The `query_type` value of the PublishedFile service.
    pub fn query_type(self) -> u32 {
        match self {
            WorkshopSort::Trend => 3,
            WorkshopSort::MostSubscribed => 9,
            WorkshopSort::Recent => 1,
            WorkshopSort::TextSearch => 12,
        }
    }
}

/// One Workshop item as the PublishedFile service describes it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopItem {
    pub id: u64,
    pub app_id: u32,
    pub creator: u64,
    pub title: String,
    /// BBCode/HTML cleaned to plain text.
    pub description: String,
    pub filename: String,
    pub file_size: u64,
    /// Manifest id of the item content (`hcontent_file`); 0 for old
    /// single-file items.
    pub manifest_id: u64,
    pub preview_url: String,
    pub previews: Vec<String>,
    pub tags: Vec<String>,
    pub subscriptions: u32,
    pub favorited: u32,
    pub views: u32,
    pub time_created: u32,
    pub time_updated: u32,
    /// Download URL of an old single-file item (empty for manifest items).
    pub legacy_url: String,
    pub banned: bool,
    pub incompatible: bool,
}

impl WorkshopItem {
    /// The Steam Community page of this item.
    pub fn page_url(&self) -> String {
        format!("https://steamcommunity.com/sharedfiles/filedetails/?id={}", self.id)
    }
}

/// One page of Workshop items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopPage {
    pub total: u32,
    pub items: Vec<WorkshopItem>,
}

/// One downloaded Workshop item on disk (from `appworkshop_<app>.acf`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstalledWorkshopItem {
    pub item_id: u64,
    pub size: u64,
    pub manifest_id: u64,
    pub time_updated: u32,
}

/// What the Workshop backend reports to the UI. `message` and error texts
/// are ready to show to the user.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkshopEvent {
    /// One page of a browse or search list (`page` starts at 1).
    Browse { app_id: u32, page: u32, result: Result<WorkshopPage, String> },
    /// The account's subscribed items for one game.
    Subscribed { app_id: u32, result: Result<WorkshopPage, String> },
    /// Details of a set of items.
    Details { result: Result<Vec<WorkshopItem>, String> },
    /// Subscribe or unsubscribe finished; `failed` says why it did not.
    Subscription { app_id: u32, item_id: u64, subscribed: bool, failed: Option<String> },
    /// The installed items of one game, from its Workshop record.
    Installed { app_id: u32, items: Vec<InstalledWorkshopItem>, error: Option<String> },
    /// A download is getting its depot key and manifest from Steam.
    Preparing { app_id: u32, item_id: u64, title: String },
    /// A download is running.
    Progress { app_id: u32, item_id: u64, bytes_done: u64, bytes_total: u64 },
    /// A download finished and the item is in place.
    InstalledItem { app_id: u32, item_id: u64, title: String, item: InstalledWorkshopItem },
    /// A download failed.
    DownloadFailed { app_id: u32, item_id: u64, message: String },
    /// A download was cancelled.
    DownloadCancelled { app_id: u32, item_id: u64 },
    /// An installed item was removed; `failed` says why it is still there.
    Removed { app_id: u32, item_id: u64, failed: Option<String> },
}
