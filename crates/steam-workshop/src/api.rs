//! The PublishedFile service over the CM connection.
//!
//! * `QueryFiles`: browse the Workshop of one app, or search it.
//! * `GetUserFiles` with type `mysubscriptions`: the account's subscribed
//!   items for one app.
//! * `GetDetails`: details of known item ids.
//! * `Subscribe` / `Unsubscribe` on the subscription list (`list_type` 1).
//! * `Vote`, `GetUserVoteSummary` and `SetSubscriptionListFromCollection`
//!   for votes and collections.
//! * `Community.GetCommentThread` / `PostCommentToThread` for the comments
//!   on a Workshop item.

use std::time::Duration;

use prost::Message;
use steam_protos::{
    published_file_details, CCommunityGetCommentThreadRequest, CCommunityGetCommentThreadResponse,
    CCommunityPostCommentToThreadRequest, CCommunityPostCommentToThreadResponse, CPublishedFileGetDetailsRequest,
    CPublishedFileGetDetailsResponse, CPublishedFileGetUserFilesRequest, CPublishedFileGetUserFilesResponse,
    CPublishedFileGetUserVoteSummaryRequest, CPublishedFileGetUserVoteSummaryResponse, CPublishedFileQueryFilesRequest,
    CPublishedFileQueryFilesResponse, CPublishedFileSetSubscriptionListFromCollectionRequest,
    CPublishedFileSetSubscriptionListFromCollectionResponse, CPublishedFileSubscribeRequest, CPublishedFileSubscribeResponse,
    CPublishedFileUnsubscribeRequest, CPublishedFileUnsubscribeResponse, CPublishedFileVoteRequest, CPublishedFileVoteResponse,
    PublishedFileDetails,
};
use steam_session::{LoggedOnSession, SessionError};
use steam_store::clean_text;

use crate::error::WorkshopError;
use crate::model::{WorkshopComment, WorkshopComments, WorkshopItem, WorkshopPage, WorkshopSort};

/// Items per browse page.
pub const PAGE_SIZE: u32 = 30;
/// Items per subscribed page. 50 is small enough that Steam never clamps it,
/// so the page offset stays correct.
pub const SUBSCRIBED_PAGE_SIZE: u32 = 50;
/// Steam's subscription list (`EUCMListType` subscribed).
const SUBSCRIBED_LIST: u32 = 1;
/// How many subscribed pages are read at most (1000 items).
const MAX_SUBSCRIBED_PAGES: u32 = 20;
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

const METHOD_QUERY: &str = "PublishedFile.QueryFiles#1";
const METHOD_USER_FILES: &str = "PublishedFile.GetUserFiles#1";
const METHOD_DETAILS: &str = "PublishedFile.GetDetails#1";
const METHOD_SUBSCRIBE: &str = "PublishedFile.Subscribe#1";
const METHOD_UNSUBSCRIBE: &str = "PublishedFile.Unsubscribe#1";
const METHOD_VOTE: &str = "PublishedFile.Vote#1";
const METHOD_USER_VOTES: &str = "PublishedFile.GetUserVoteSummary#1";
const METHOD_COLLECTION: &str = "PublishedFile.SetSubscriptionListFromCollection#1";
const METHOD_COMMENTS: &str = "Community.GetCommentThread#1";
const METHOD_POST_COMMENT: &str = "Community.PostCommentToThread#1";
/// `ECommentThreadType::k_ECommentThreadTypePublishedFile_Public`.
const COMMENT_THREAD_PUBLISHED_FILE: i32 = 5;
/// How many comments one request asks for.
const COMMENT_PAGE: i32 = 50;

async fn call<Req, Resp>(session: &mut LoggedOnSession, method: &str, request: &Req) -> Result<Resp, WorkshopError>
where
    Req: Message,
    Resp: Message + Default,
{
    match tokio::time::timeout(CALL_TIMEOUT, session.call_service_method(method, request)).await {
        Ok(Ok(response)) => Ok(response),
        Ok(Err(error)) => Err(WorkshopError::Session(error)),
        Err(_) => Err(WorkshopError::Session(SessionError::Timeout)),
    }
}

/// Browse (or search) the Workshop of `app_id`. `page` starts at 1.
pub async fn query_files(
    session: &mut LoggedOnSession,
    app_id: u32,
    sort: WorkshopSort,
    search: &str,
    page: u32,
) -> Result<WorkshopPage, WorkshopError> {
    let text = search.trim();
    let sort = if sort == WorkshopSort::TextSearch && text.is_empty() {
        WorkshopSort::Trend
    } else {
        sort
    };
    let request = CPublishedFileQueryFilesRequest {
        query_type: Some(sort.query_type()),
        page: Some(page.max(1)),
        numperpage: Some(PAGE_SIZE),
        creator_appid: Some(0),
        appid: Some(app_id),
        search_text: if text.is_empty() { None } else { Some(text.to_string()) },
        cache_max_age_seconds: Some(0),
        language: Some(0),
        return_vote_data: Some(true),
        return_tags: Some(true),
        return_kv_tags: Some(false),
        return_previews: Some(true),
        return_children: Some(sort == WorkshopSort::Collections),
        return_short_description: Some(true),
        return_for_sale_data: Some(false),
        return_metadata: Some(false),
        return_details: Some(true),
        filetype: sort.file_type(),
        strip_description_bbcode: Some(false),
        ..Default::default()
    };
    let response: CPublishedFileQueryFilesResponse = call(session, METHOD_QUERY, &request).await?;
    let items = items_from_proto(&response.publishedfiledetails);
    Ok(WorkshopPage {
        total: response.total.unwrap_or(0).max(items.len() as u32),
        items,
    })
}

/// The items the account `steam_id` is subscribed to for `app_id`.
pub async fn fetch_subscribed(
    session: &mut LoggedOnSession,
    steam_id: u64,
    app_id: u32,
) -> Result<WorkshopPage, WorkshopError> {
    let mut items: Vec<WorkshopItem> = Vec::new();
    let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let mut total = 0u32;
    for page in 1..=MAX_SUBSCRIBED_PAGES {
        let request = CPublishedFileGetUserFilesRequest {
            steamid: Some(steam_id),
            appid: Some(app_id),
            page: Some(page),
            numperpage: Some(SUBSCRIBED_PAGE_SIZE),
            r#type: Some("mysubscriptions".to_string()),
            sortmethod: Some("lastupdated".to_string()),
            cache_max_age_seconds: Some(0),
            language: Some(0),
            return_vote_data: Some(true),
            return_tags: Some(true),
            return_kv_tags: Some(false),
            return_previews: Some(true),
            return_children: Some(false),
            return_short_description: Some(true),
            return_for_sale_data: Some(false),
            return_metadata: Some(false),
            strip_description_bbcode: Some(false),
            ..Default::default()
        };
        let response: CPublishedFileGetUserFilesResponse = call(session, METHOD_USER_FILES, &request).await?;
        total = response.total.unwrap_or(0);
        let received = response.publishedfiledetails.len();
        let mut added = 0usize;
        for item in items_from_proto(&response.publishedfiledetails) {
            if seen.insert(item.id) {
                items.push(item);
                added += 1;
            }
        }
        // Stop at the end: no reply, nothing new, or all items seen.
        if received == 0 || added == 0 || items.len() as u32 >= total {
            break;
        }
    }
    Ok(WorkshopPage {
        total: total.max(items.len() as u32),
        items,
    })
}

async fn fetch_details_raw(
    session: &mut LoggedOnSession,
    ids: &[u64],
    include_children: bool,
) -> Result<Vec<PublishedFileDetails>, WorkshopError> {
    let request = CPublishedFileGetDetailsRequest {
        publishedfileids: ids.iter().copied().take(100).collect(),
        includetags: Some(true),
        includeadditionalpreviews: Some(true),
        includechildren: Some(include_children),
        includekvtags: Some(false),
        includevotes: Some(true),
        short_description: Some(true),
        includeforsaledata: Some(false),
        includemetadata: Some(false),
        language: Some(0),
        strip_description_bbcode: Some(false),
        ..Default::default()
    };
    let response: CPublishedFileGetDetailsResponse = call(session, METHOD_DETAILS, &request).await?;
    Ok(response.publishedfiledetails)
}

/// Details of the given item ids, in the order Steam sends them. A
/// collection also brings the details of its items (up to 50).
pub async fn get_details(session: &mut LoggedOnSession, ids: &[u64]) -> Result<Vec<WorkshopItem>, WorkshopError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let details = fetch_details_raw(session, &ids[..ids.len().min(100)], true).await?;
    let mut child_ids: Vec<u64> = Vec::new();
    for entry in &details {
        for child in &entry.children {
            let Some(id) = child.publishedfileid else {
                continue;
            };
            if id != 0 && !ids.contains(&id) && !child_ids.contains(&id) {
                child_ids.push(id);
            }
        }
    }
    child_ids.truncate(50);
    let mut items = items_from_proto(&details);
    if !child_ids.is_empty() {
        if let Ok(extra) = fetch_details_raw(session, &child_ids, false).await {
            for item in items_from_proto(&extra) {
                if !items.iter().any(|existing| existing.id == item.id) {
                    items.push(item);
                }
            }
        }
    }
    Ok(items)
}

/// Vote up (or take the vote back) on one Workshop item.
pub async fn vote(session: &mut LoggedOnSession, item_id: u64, vote_up: bool) -> Result<(), WorkshopError> {
    let request = CPublishedFileVoteRequest {
        publishedfileid: Some(item_id),
        vote_up: Some(vote_up),
    };
    let _: CPublishedFileVoteResponse = call(session, METHOD_VOTE, &request).await?;
    Ok(())
}

/// The account's votes for these items as `(item id, voted up)`.
pub async fn get_user_votes(session: &mut LoggedOnSession, ids: &[u64]) -> Result<Vec<(u64, bool)>, WorkshopError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let request = CPublishedFileGetUserVoteSummaryRequest {
        publishedfileids: ids.iter().copied().take(100).collect(),
    };
    let response: CPublishedFileGetUserVoteSummaryResponse = call(session, METHOD_USER_VOTES, &request).await?;
    Ok(response
        .summaries
        .into_iter()
        .filter_map(|summary| {
            let id = summary.publishedfileid?;
            if id == 0 || !summary.vote_for.unwrap_or(false) {
                return None;
            }
            Some((id, true))
        })
        .collect())
}

/// Subscribe the account to every item of a collection (`add_only` keeps the
/// items that are already in the subscription list).
pub async fn subscribe_collection(
    session: &mut LoggedOnSession,
    app_id: u32,
    collection_id: u64,
    add_only: bool,
) -> Result<(), WorkshopError> {
    let request = CPublishedFileSetSubscriptionListFromCollectionRequest {
        appid: Some(app_id),
        list_type: Some(SUBSCRIBED_LIST),
        publishedfileid: Some(collection_id),
        add_only: Some(add_only),
    };
    let _: CPublishedFileSetSubscriptionListFromCollectionResponse = call(session, METHOD_COLLECTION, &request).await?;
    Ok(())
}

/// Subscribe the account to one Workshop item.
pub async fn subscribe(session: &mut LoggedOnSession, app_id: u32, item_id: u64) -> Result<(), WorkshopError> {
    let request = CPublishedFileSubscribeRequest {
        publishedfileid: Some(item_id),
        list_type: Some(SUBSCRIBED_LIST),
        appid: Some(app_id as i32),
        notify_client: Some(true),
        include_dependencies: Some(false),
    };
    let _: CPublishedFileSubscribeResponse = call(session, METHOD_SUBSCRIBE, &request).await?;
    Ok(())
}

/// Remove one Workshop item from the account's subscriptions.
pub async fn unsubscribe(session: &mut LoggedOnSession, app_id: u32, item_id: u64) -> Result<(), WorkshopError> {
    let request = CPublishedFileUnsubscribeRequest {
        publishedfileid: Some(item_id),
        list_type: Some(SUBSCRIBED_LIST),
        appid: Some(app_id as i32),
        notify_client: Some(true),
    };
    let _: CPublishedFileUnsubscribeResponse = call(session, METHOD_UNSUBSCRIBE, &request).await?;
    Ok(())
}

fn comments_from_proto(response: &CCommunityGetCommentThreadResponse) -> WorkshopComments {
    let comments: Vec<WorkshopComment> = response
        .comments
        .iter()
        .filter(|comment| !comment.deleted.unwrap_or(false) && !comment.hidden.unwrap_or(false))
        .filter_map(|comment| {
            let text = clean_text(comment.text.as_deref().unwrap_or(""));
            if text.is_empty() {
                return None;
            }
            Some(WorkshopComment {
                id: comment.gidcomment.unwrap_or(0),
                author: comment.steamid.unwrap_or(0),
                timestamp: comment.timestamp.unwrap_or(0),
                text,
                upvotes: comment.upvotes.unwrap_or(0),
            })
        })
        .collect();
    WorkshopComments {
        total: response.total_count.unwrap_or(0).max(comments.len() as i32) as u32,
        comments,
        can_post: response.can_post.unwrap_or(true),
    }
}

/// Load the comment thread of one Workshop item.
pub async fn fetch_comments(session: &mut LoggedOnSession, item: &WorkshopItem) -> Result<WorkshopComments, WorkshopError> {
    let request = CCommunityGetCommentThreadRequest {
        steamid: Some(item.creator),
        comment_thread_type: Some(COMMENT_THREAD_PUBLISHED_FILE),
        gidfeature: Some(item.id),
        gidfeature2: Some(item.id),
        start: Some(0),
        count: Some(COMMENT_PAGE),
        oldest_first: Some(false),
        ..Default::default()
    };
    let response: CCommunityGetCommentThreadResponse = call(session, METHOD_COMMENTS, &request).await?;
    Ok(comments_from_proto(&response))
}

/// Post a comment on one Workshop item.
pub async fn post_comment(session: &mut LoggedOnSession, item: &WorkshopItem, text: &str) -> Result<(), WorkshopError> {
    let request = CCommunityPostCommentToThreadRequest {
        steamid: Some(item.creator),
        comment_thread_type: Some(COMMENT_THREAD_PUBLISHED_FILE),
        gidfeature: Some(item.id),
        gidfeature2: Some(item.id),
        text: Some(text.to_string()),
        ..Default::default()
    };
    let _: CCommunityPostCommentToThreadResponse = call(session, METHOD_POST_COMMENT, &request).await?;
    Ok(())
}

/// Turn Steam's file list into items, skipping entries that failed or that
/// Steam hides (banned, incompatible or not a Workshop item).
fn items_from_proto(details: &[PublishedFileDetails]) -> Vec<WorkshopItem> {
    details.iter().filter_map(item_from_proto).collect()
}

fn item_from_proto(details: &PublishedFileDetails) -> Option<WorkshopItem> {
    let id = details.publishedfileid?;
    if id == 0 {
        return None;
    }
    // EResult 1 = OK; entries without a result code are kept.
    if let Some(result) = details.result {
        if result != 1 {
            return None;
        }
    }
    if details.banned.unwrap_or(false) || details.incompatible.unwrap_or(false) {
        return None;
    }
    let preview_url = details
        .preview_url
        .clone()
        .filter(|url| !url.trim().is_empty())
        .or_else(|| {
            details
                .previews
                .iter()
                .filter_map(|preview| preview.url.clone())
                .find(|url| !url.trim().is_empty())
        })
        .or_else(|| details.image_url.clone().filter(|url| !url.trim().is_empty()))
        .unwrap_or_default();
    let previews: Vec<String> = details
        .previews
        .iter()
        .filter_map(|preview: &published_file_details::Preview| preview.url.clone())
        .filter(|url| !url.trim().is_empty())
        .collect();
    let tags: Vec<String> = details
        .tags
        .iter()
        .filter_map(|tag: &published_file_details::Tag| {
            tag.display_name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .or_else(|| tag.tag.clone())
        })
        .collect();
    let description_raw = details
        .file_description
        .clone()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| details.short_description.clone())
        .unwrap_or_default();
    let children: Vec<u64> = details
        .children
        .iter()
        .filter_map(|child: &published_file_details::Child| child.publishedfileid)
        .filter(|id| *id != 0)
        .collect();
    let (votes_up, votes_down) = details
        .vote_data
        .as_ref()
        .map(|vote| (vote.votes_up.unwrap_or(0), vote.votes_down.unwrap_or(0)))
        .unwrap_or((0, 0));
    Some(WorkshopItem {
        id,
        app_id: details.consumer_appid.unwrap_or(0),
        creator: details.creator.unwrap_or(0),
        title: clean_text(details.title.as_deref().unwrap_or("")),
        description: clean_text(&description_raw),
        filename: details.filename.clone().unwrap_or_default(),
        file_size: details.file_size.unwrap_or(0),
        manifest_id: details.hcontent_file.unwrap_or(0),
        preview_url,
        previews,
        tags,
        subscriptions: details.subscriptions.unwrap_or(0),
        favorited: details.favorited.unwrap_or(0),
        views: details.views.unwrap_or(0),
        file_type: details.file_type.unwrap_or(0),
        children,
        votes_up,
        votes_down,
        can_subscribe: details.can_subscribe.unwrap_or(true),
        time_created: details.time_created.unwrap_or(0),
        time_updated: details.time_updated.unwrap_or(0),
        legacy_url: details.file_url.clone().unwrap_or_default(),
        banned: false,
        incompatible: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_a_workshop_file_into_an_item() {
        let details = PublishedFileDetails {
            result: Some(1),
            publishedfileid: Some(123456789),
            creator: Some(76561198000000000),
            consumer_appid: Some(4000),
            filename: Some("addon.vpk".to_string()),
            file_size: Some(4096),
            hcontent_file: Some(987654321),
            title: Some("My [b]Mod[/b]".to_string()),
            file_description: Some("[b]Adds[/b] things &amp; more".to_string()),
            preview_url: Some("https://images.example/preview.jpg".to_string()),
            time_created: Some(1700000000),
            time_updated: Some(1700000100),
            subscriptions: Some(55),
            favorited: Some(7),
            views: Some(900),
            ..Default::default()
        };
        let item = item_from_proto(&details).unwrap();
        assert_eq!(item.id, 123456789);
        assert_eq!(item.app_id, 4000);
        assert_eq!(item.title, "My Mod");
        assert_eq!(item.description, "Adds things & more");
        assert_eq!(item.manifest_id, 987654321);
        assert_eq!(item.preview_url, "https://images.example/preview.jpg");
        assert_eq!(item.subscriptions, 55);
        assert_eq!(item.page_url(), "https://steamcommunity.com/sharedfiles/filedetails/?id=123456789");
    }

    #[test]
    fn skips_failed_and_banned_entries() {
        let missing = PublishedFileDetails {
            result: Some(9),
            publishedfileid: Some(1),
            ..Default::default()
        };
        let banned = PublishedFileDetails {
            result: Some(1),
            publishedfileid: Some(2),
            banned: Some(true),
            ..Default::default()
        };
        let ok = PublishedFileDetails {
            result: Some(1),
            publishedfileid: Some(3),
            title: Some("Fine".to_string()),
            ..Default::default()
        };
        let items = items_from_proto(&[missing, banned, ok]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 3);
    }

    #[test]
    fn sort_maps_to_steam_query_types() {
        assert_eq!(WorkshopSort::Trend.query_type(), 3);
        assert_eq!(WorkshopSort::MostSubscribed.query_type(), 9);
        assert_eq!(WorkshopSort::Recent.query_type(), 1);
        assert_eq!(WorkshopSort::TextSearch.query_type(), 12);
        assert_eq!(WorkshopSort::Collections.file_type(), Some(2));
        assert_eq!(WorkshopSort::Trend.file_type(), None);
    }

    #[test]
    fn collection_children_and_votes_are_kept() {
        let details = PublishedFileDetails {
            result: Some(1),
            publishedfileid: Some(500),
            title: Some("My Collection".to_string()),
            file_type: Some(2),
            children: vec![
                published_file_details::Child { publishedfileid: Some(1), ..Default::default() },
                published_file_details::Child { publishedfileid: Some(2), ..Default::default() },
            ],
            vote_data: Some(published_file_details::VoteData {
                votes_up: Some(12),
                votes_down: Some(1),
                ..Default::default()
            }),
            ..Default::default()
        };
        let item = item_from_proto(&details).unwrap();
        assert!(item.is_collection());
        assert_eq!(item.children, vec![1, 2]);
        assert_eq!(item.votes_up, 12);
        assert_eq!(item.votes_down, 1);
    }

    #[test]
    fn comments_are_cleaned_and_empty_ones_skipped() {
        let response = CCommunityGetCommentThreadResponse {
            comments: vec![
                steam_protos::CCommunityComment {
                    gidcomment: Some(9),
                    steamid: Some(76561198000000000),
                    timestamp: Some(1700000000),
                    text: Some("[b]Great[/b] mod".to_string()),
                    upvotes: Some(3),
                    ..Default::default()
                },
                steam_protos::CCommunityComment { gidcomment: Some(10), deleted: Some(true), ..Default::default() },
                steam_protos::CCommunityComment { gidcomment: Some(11), text: Some("  ".to_string()), ..Default::default() },
            ],
            total_count: Some(4),
            can_post: Some(true),
            ..Default::default()
        };
        let comments = comments_from_proto(&response);
        assert_eq!(comments.total, 4);
        assert_eq!(comments.comments.len(), 1);
        assert_eq!(comments.comments[0].text, "Great mod");
        assert_eq!(comments.comments[0].upvotes, 3);
        assert!(comments.can_post);
    }
}
