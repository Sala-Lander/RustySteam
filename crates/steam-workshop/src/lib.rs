//! Steam Workshop for RustySteam.
//!
//! This crate owns everything a Workshop browser and downloader need that is
//! not UI:
//! * the PublishedFile service over the CM connection (`QueryFiles`,
//!   `GetDetails`, `GetUserFiles`, `Subscribe`, `Unsubscribe`, `Vote`,
//!   `SetSubscriptionListFromCollection`) and the `Community` comment thread
//!   calls in [`api`];
//! * the local Workshop layout and Valve's `appworkshop_<app>.acf` record in
//!   [`local`];
//! * downloading the content of one item: its manifest from the game's
//!   Workshop depot on the content servers, or an old single-file item from
//!   its Steam URL, into `workshop/content/<app>/<item>` in [`download`].
//!
//! A Workshop item's content is one manifest (`hcontent_file`) of the game's
//! Workshop depot. That depot is `depots.workshopdepot` in the game's PICS
//! app info when Steam lists one, and the app id itself otherwise. The
//! manifest, depot key, chunk download and file writing are the same ones
//! game installs use (`steam-content` + `steam-install`).

mod api;
mod download;
mod error;
mod local;
mod model;

pub use api::{
    fetch_comments, fetch_subscribed, get_details, get_user_votes, post_comment, query_files, subscribe,
    subscribe_collection, unsubscribe, vote, PAGE_SIZE, SUBSCRIBED_PAGE_SIZE,
};
pub use download::{prepare, run_download, DownloadPlan, DownloadProgress, Downloaded};
pub use error::{session_message, WorkshopError};
pub use local::{
    content_dir, content_root, installed_manifest, read_installed, record_install, record_remove, record_path,
    remove_item_files, remove_staging, staging_dir, workshop_dir,
};
pub use model::*;
