//! Steam wishlist: the list comes from Steam's Web API (with an app access
//! token from the CM connection, so a private wishlist works too); adding and
//! removing go over the unified protobuf service `Wishlist` on the CM
//! connection.
//!
//! The vendored proto set does not include `service_wishlist.proto`, so the few
//! request/response messages used here are declared with prost directly.

use std::collections::HashSet;
use std::time::Duration;

use prost::Message;
use serde::Deserialize;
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

/// Request of `Authentication.GenerateAccessTokenForApp#1`.
#[derive(Clone, PartialEq, Message)]
struct AccessTokenRequest {
    #[prost(string, optional, tag = "1")]
    refresh_token: Option<String>,
    #[prost(fixed64, optional, tag = "2")]
    steamid: Option<u64>,
    /// `ETokenRenewalType`: 0 = None, 1 = Allow.
    #[prost(int32, optional, tag = "3")]
    renewal_type: Option<i32>,
}

/// Response of `Authentication.GenerateAccessTokenForApp#1`.
#[derive(Clone, PartialEq, Message)]
struct AccessTokenResponse {
    #[prost(string, optional, tag = "1")]
    access_token: Option<String>,
    #[prost(string, optional, tag = "2")]
    refresh_token: Option<String>,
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

/// Why loading the wishlist failed.
#[derive(Debug)]
pub enum WishlistError {
    /// The CM connection failed, or Steam refused the token request.
    Session(SessionError),
    /// The Web API could not be reached or gave no usable answer.
    Message(String),
}

const METHOD_GET: &str = "Wishlist.GetWishlist#1";
const METHOD_ADD: &str = "Wishlist.AddToWishlist#1";
const METHOD_REMOVE: &str = "Wishlist.RemoveFromWishlist#1";
const METHOD_ACCESS_TOKEN: &str = "Authentication.GenerateAccessTokenForApp#1";
const WISHLIST_API: &str = "https://api.steampowered.com/IWishlistService/GetWishlist/v1/";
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

fn is_connection_error(error: &SessionError) -> bool {
    !matches!(error, SessionError::ServiceMethodFailed { .. })
}

#[derive(Debug, Deserialize)]
struct RawWishlistEnvelope {
    #[serde(default)]
    response: Option<RawWishlist>,
}

#[derive(Debug, Deserialize, Default)]
struct RawWishlist {
    #[serde(default)]
    items: Option<Vec<RawWishlistItem>>,
}

#[derive(Debug, Deserialize)]
struct RawWishlistItem {
    #[serde(default)]
    appid: u32,
    #[serde(default)]
    priority: u32,
    #[serde(default)]
    date_added: u64,
}

fn sorted_unique(mut items: Vec<(u32, u32, u64)>) -> Vec<u32> {
    // Priority 0 (or missing) means the end of the list; newest additions last.
    items.sort_by_key(|(app_id, priority, date_added)| {
        (if *priority == 0 { u32::MAX } else { *priority }, *date_added, *app_id)
    });
    let mut seen = HashSet::with_capacity(items.len());
    let mut ids = Vec::with_capacity(items.len());
    for (app_id, _, _) in items {
        if seen.insert(app_id) {
            ids.push(app_id);
        }
    }
    ids
}

/// Parse an `IWishlistService/GetWishlist` answer into sorted, unique app IDs.
pub fn parse_wishlist(body: &str, authenticated: bool) -> Result<Vec<u32>, String> {
    let envelope: RawWishlistEnvelope =
        serde_json::from_str(body).map_err(|_| "Steam sent an unexpected wishlist answer.".to_string())?;
    let Some(response) = envelope.response else {
        return Err("Steam sent an unexpected wishlist answer.".to_string());
    };
    let Some(raw_items) = response.items else {
        if authenticated {
            // With an access token, no items means an empty wishlist.
            return Ok(Vec::new());
        }
        return Err(
            "Steam did not return your wishlist. Make your Steam profile and wishlist public, then try again."
                .to_string(),
        );
    };
    let items = raw_items
        .into_iter()
        .filter(|item| item.appid > 0)
        .map(|item| (item.appid, item.priority, item.date_added))
        .collect();
    Ok(sorted_unique(items))
}

async fn fetch_wishlist_web(steam_id: u64, access_token: Option<&str>) -> Result<Vec<u32>, String> {
    let steamid = steam_id.to_string();
    let mut query: Vec<(&str, &str)> = vec![("steamid", steamid.as_str())];
    if let Some(token) = access_token {
        query.push(("access_token", token));
    }
    // Never put the access token in an error text.
    let response = crate::client()
        .get(WISHLIST_API)
        .query(&query)
        .send()
        .await
        .map_err(|_| "Could not reach Steam. Check your internet and try again.".to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Steam returned an error (HTTP {}).", status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|_| "Steam sent an answer that could not be read.".to_string())?;
    parse_wishlist(&body, access_token.is_some())
}

/// Ask the CM connection for a short-lived Store access token of this account.
async fn generate_access_token(
    session: &mut LoggedOnSession,
    steam_id: u64,
    refresh_token: &str,
) -> Result<Option<String>, SessionError> {
    let request = AccessTokenRequest {
        refresh_token: Some(refresh_token.to_string()),
        steamid: Some(steam_id),
        renewal_type: Some(0),
    };
    let response: AccessTokenResponse = call_service(session, METHOD_ACCESS_TOKEN, &request).await?;
    Ok(response.access_token.filter(|token| !token.is_empty()))
}

fn wishlist_from_cm(items: Vec<WishlistItem>) -> Vec<u32> {
    let items = items
        .into_iter()
        .filter_map(|item| {
            let app_id = item.appid?;
            if app_id == 0 {
                return None;
            }
            Some((app_id, item.priority.unwrap_or(u32::MAX), item.date_added.unwrap_or(0) as u64))
        })
        .collect();
    sorted_unique(items)
}

/// Fetch the app IDs on the wishlist of `steam_id`, in wishlist order.
pub async fn fetch_wishlist(
    session: &mut LoggedOnSession,
    steam_id: u64,
    refresh_token: &str,
) -> Result<Vec<u32>, WishlistError> {
    if steam_id == 0 {
        return Err(WishlistError::Message(
            "Steam did not say which account is signed in. Sign in again.".to_string(),
        ));
    }
    let mut first_error: Option<WishlistError> = None;
    if !refresh_token.is_empty() {
        match generate_access_token(session, steam_id, refresh_token).await {
            Ok(Some(token)) => match fetch_wishlist_web(steam_id, Some(&token)).await {
                Ok(ids) => return Ok(ids),
                Err(message) => first_error = Some(WishlistError::Message(message)),
            },
            Ok(None) => {
                first_error = Some(WishlistError::Message(
                    "Steam did not give a Store access token.".to_string(),
                ))
            }
            Err(error) if is_connection_error(&error) => return Err(WishlistError::Session(error)),
            Err(error) => first_error = Some(WishlistError::Session(error)),
        }
    }
    // The public endpoint works for a public wishlist. It is also a fallback
    // when the token request is refused.
    match fetch_wishlist_web(steam_id, None).await {
        Ok(ids) => return Ok(ids),
        Err(public_error) => {
            if first_error.is_none() {
                first_error = Some(WishlistError::Message(public_error));
            }
        }
    }
    // Last resort: the CM service method, which works on some sessions even
    // when the Web API does not answer.
    match call_service::<_, WishlistGetResponse>(
        session,
        METHOD_GET,
        &WishlistGetRequest { steamid: Some(steam_id) },
    )
    .await
    {
        Ok(response) => Ok(wishlist_from_cm(response.items)),
        Err(error) if is_connection_error(&error) => Err(WishlistError::Session(error)),
        Err(_) => Err(first_error.unwrap_or_else(|| {
            WishlistError::Message("Could not load your Steam wishlist. Try again.".to_string())
        })),
    }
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

    #[test]
    fn access_token_messages_round_trip() {
        let request = AccessTokenRequest {
            refresh_token: Some("refresh".to_string()),
            steamid: Some(7),
            renewal_type: Some(0),
        };
        let decoded = AccessTokenRequest::decode(request.encode_to_vec().as_slice()).unwrap();
        assert_eq!(decoded.refresh_token.as_deref(), Some("refresh"));
        assert_eq!(decoded.steamid, Some(7));
        let response = AccessTokenResponse {
            access_token: Some("access".to_string()),
            refresh_token: None,
        };
        let decoded = AccessTokenResponse::decode(response.encode_to_vec().as_slice()).unwrap();
        assert_eq!(decoded.access_token.as_deref(), Some("access"));
    }

    #[test]
    fn parses_wishlist_sorted_and_unique() {
        let body = r#"{"response":{"items":[
            {"appid":620,"priority":2,"date_added":20},
            {"appid":400,"priority":1,"date_added":10},
            {"appid":300,"priority":0,"date_added":5},
            {"appid":620,"priority":3,"date_added":30},
            {"appid":0,"priority":1,"date_added":1}
        ]}}"#;
        let ids = parse_wishlist(body, true).unwrap();
        assert_eq!(ids, vec![400, 620, 300]);
    }

    #[test]
    fn parses_wishlist_empty_and_private() {
        // With a token, an absent item list means an empty wishlist.
        assert_eq!(parse_wishlist(r#"{"response":{}}"#, true).unwrap(), Vec::<u32>::new());
        // Without a token, it means the wishlist is not public.
        assert!(parse_wishlist(r#"{"response":{}}"#, false).is_err());
        assert!(parse_wishlist("not json", true).is_err());
    }
}
