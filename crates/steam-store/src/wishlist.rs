//! Steam wishlist over the unified protobuf service `Wishlist` on the CM connection.
//!
//! The vendored proto set does not include `service_wishlist.proto`, so the few
//! request/response messages used here are declared with prost directly.

use std::time::Duration;

use prost::Message;
use steam_session::{LoggedOnSession, SessionError};

#[derive(Clone, PartialEq, Message)]
pub struct WishlistAddRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistAddResponse {
    #[prost(uint32, optional, tag = "1")]
    pub wishlist_count: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistRemoveRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistRemoveResponse {
    #[prost(uint32, optional, tag = "1")]
    pub wishlist_count: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistGetRequest {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistItem {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub priority: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub date_added: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WishlistGetResponse {
    #[prost(message, repeated, tag = "1")]
    pub items: Vec<WishlistItem>,
}

const METHOD_GET: &str = "Wishlist.GetWishlist#1";
const METHOD_ADD: &str = "Wishlist.AddToWishlist#1";
const METHOD_REMOVE: &str = "Wishlist.RemoveFromWishlist#1";
const CALL_TIMEOUT: Duration = Duration::from_secs(20);

async fn call_service<Req, Resp>(
    session: &mut LoggedOnSession,
    method: &str,
    request: &Req,
) -> Result<Resp, SessionError>
where
    Req: Message,
    Resp: Message + Default,
{
    match tokio::time::timeout(CALL_TIMEOUT, session.call_service_method(method, request)).await {
        Ok(result) => result,
        Err(_) => Err(SessionError::Timeout),
    }
}

/// Fetch the app IDs on the wishlist of `steam_id`, in wishlist order.
pub async fn fetch_wishlist(session: &mut LoggedOnSession, steam_id: u64) -> Result<Vec<u32>, SessionError> {
    let request = WishlistGetRequest { steamid: Some(steam_id) };
    let response: WishlistGetResponse = call_service(session, METHOD_GET, &request).await?;
    let mut items: Vec<(u32, u32, u32)> = response
        .items
        .into_iter()
        .filter_map(|item| {
            let app_id = item.appid?;
            if app_id == 0 {
                return None;
            }
            let priority = item.priority.unwrap_or(u32::MAX);
            let date_added = item.date_added.unwrap_or(0);
            Some((app_id, priority, date_added))
        })
        .collect();
    // Priority 0 (or missing) means the end of the list; newest additions last.
    items.sort_by_key(|(app_id, priority, date_added)| (if *priority == 0 { u32::MAX } else { *priority }, *date_added, *app_id));
    let mut ids: Vec<u32> = Vec::with_capacity(items.len());
    for (app_id, _, _) in items {
        if !ids.contains(&app_id) {
            ids.push(app_id);
        }
    }
    Ok(ids)
}

/// Add one app to the wishlist.
pub async fn add_to_wishlist(session: &mut LoggedOnSession, app_id: u32) -> Result<(), SessionError> {
    let request = WishlistAddRequest { appid: Some(app_id) };
    let _response: WishlistAddResponse = call_service(session, METHOD_ADD, &request).await?;
    Ok(())
}

/// Remove one app from the wishlist.
pub async fn remove_from_wishlist(session: &mut LoggedOnSession, app_id: u32) -> Result<(), SessionError> {
    let request = WishlistRemoveRequest { appid: Some(app_id) };
    let _response: WishlistRemoveResponse = call_service(session, METHOD_REMOVE, &request).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wishlist_messages_round_trip() {
        let request = WishlistAddRequest { appid: Some(620) };
        let bytes = request.encode_to_vec();
        let decoded = WishlistAddRequest::decode(bytes.as_slice()).unwrap();
        assert_eq!(decoded.appid, Some(620));

        let response = WishlistGetResponse {
            items: vec![WishlistItem { appid: Some(400), priority: Some(1), date_added: Some(10) }],
        };
        let decoded = WishlistGetResponse::decode(response.encode_to_vec().as_slice()).unwrap();
        assert_eq!(decoded.items[0].appid, Some(400));
    }
}
