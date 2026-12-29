#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkshopSort {

    #[default]
    Trend,

    MostSubscribed,

    Recent,

    TextSearch,

    Collections,
}

impl WorkshopSort {

    pub fn query_type(self) -> u32 {
        match self {
            WorkshopSort::Trend => 3,
            WorkshopSort::MostSubscribed => 9,
            WorkshopSort::Recent => 1,
            WorkshopSort::TextSearch => 12,
            WorkshopSort::Collections => 9,
        }
    }

    pub fn file_type(self) -> Option<u32> {
        match self {
            WorkshopSort::Collections => Some(2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopItem {
    pub id: u64,
    pub app_id: u32,
    pub creator: u64,
    pub title: String,

    pub description: String,
    pub filename: String,
    pub file_size: u64,

    pub manifest_id: u64,
    pub preview_url: String,
    pub previews: Vec<String>,
    pub tags: Vec<String>,
    pub subscriptions: u32,
    pub favorited: u32,
    pub views: u32,

    pub file_type: u32,

    pub children: Vec<u64>,
    pub votes_up: u32,
    pub votes_down: u32,

    pub can_subscribe: bool,
    pub time_created: u32,
    pub time_updated: u32,

    pub legacy_url: String,
}

impl WorkshopItem {

    pub fn page_url(&self) -> String {
        format!("https://steamcommunity.com/sharedfiles/filedetails/?id={}", self.id)
    }
}

impl WorkshopItem {

    pub fn is_collection(&self) -> bool {
        self.file_type == 2 || !self.children.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopPage {
    pub total: u32,
    pub items: Vec<WorkshopItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopComment {
    pub id: u64,
    pub author: u64,

    pub timestamp: u32,

    pub text: String,
    pub upvotes: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopComments {
    pub total: u32,
    pub comments: Vec<WorkshopComment>,

    pub can_post: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstalledWorkshopItem {
    pub item_id: u64,
    pub size: u64,
    pub manifest_id: u64,
    pub time_updated: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkshopEvent {

    Browse { app_id: u32, page: u32, sort: WorkshopSort, search: String, result: Result<WorkshopPage, String> },

    Subscribed { app_id: u32, result: Result<WorkshopPage, String> },

    Details { ids: Vec<u64>, result: Result<Vec<WorkshopItem>, String> },

    Subscription { app_id: u32, item_id: u64, subscribed: bool, failed: Option<String> },

    Installed { app_id: u32, items: Vec<InstalledWorkshopItem>, error: Option<String> },

    Preparing { app_id: u32, item_id: u64, title: String },

    Progress { app_id: u32, item_id: u64, bytes_done: u64, bytes_total: u64 },

    DownloadPaused { app_id: u32, item_id: u64, bytes_done: u64, bytes_total: u64 },

    InstalledItem { app_id: u32, item_id: u64, title: String, item: InstalledWorkshopItem },

    DownloadFailed { app_id: u32, item_id: u64, message: String },

    DownloadCancelled { app_id: u32, item_id: u64 },

    Removed { app_id: u32, item_id: u64, failed: Option<String> },

    Comments { item_id: u64, result: Result<WorkshopComments, String> },

    CommentPosted { item_id: u64, failed: Option<String> },

    Voted { item_id: u64, vote_up: bool, failed: Option<String> },

    Votes { votes: Vec<(u64, bool)> },

    CollectionSubscribed { app_id: u32, item_id: u64, failed: Option<String> },
}
