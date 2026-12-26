//! Friend profiles: the public Steam Community profile (avatar, online
//! state, status message, member since) and the friend's games with hours
//! from `Player.GetOwnedGames`.
//!
//! The profile page is public XML on steamcommunity.com. Owned games come
//! from the Steam CM service and only work when the friend shares their game
//! list. Both parts are best effort: a profile with only an avatar still
//! shows, with a note that says why the games are missing.

use std::time::Duration;

use steam_protos::{CPlayerGetOwnedGamesRequest, CPlayerGetOwnedGamesResponse, CPlayerGetPlayerLinkDetailsRequest, CPlayerGetPlayerLinkDetailsResponse};
use steam_session::{LoggedOnSession, SessionError};

use crate::model::{FriendProfile, ProfileGame};

const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Fields of the Steam Community profile XML we show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileXml {
    pub name: String,
    pub avatar_url: String,
    pub online_state: String,
    pub status_message: String,
    pub privacy: String,
    pub member_since: String,
    pub location: String,
}

fn xml_tag(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let rest = &body[start..];
    let end = rest.find(&close)?;
    let mut text = rest[..end].trim();
    if let Some(inner) = text.strip_prefix("<![CDATA[") {
        text = inner.strip_suffix("]]>").unwrap_or(inner);
    }
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// Read the fields we use from the profile XML. An `<error>` answer gives
/// an empty profile.
pub fn parse_profile_xml(body: &str) -> ProfileXml {
    if body.contains("<error>") && !body.contains("<steamID64>") {
        return ProfileXml::default();
    }
    ProfileXml {
        name: xml_tag(body, "steamID").unwrap_or_default(),
        avatar_url: xml_tag(body, "avatarFull").unwrap_or_default(),
        online_state: xml_tag(body, "onlineState").unwrap_or_default(),
        status_message: xml_tag(body, "stateMessage").unwrap_or_default(),
        privacy: xml_tag(body, "privacyState").unwrap_or_default(),
        member_since: xml_tag(body, "memberSince").unwrap_or_default(),
        location: xml_tag(body, "location").unwrap_or_default(),
    }
}

/// Fold one `GetOwnedGames` answer into the profile: games sorted by
/// playtime (most played first, top 12 kept), the total playtime and the
/// number of games. Games without a name are skipped.
pub fn apply_owned_games(profile: &mut FriendProfile, response: &CPlayerGetOwnedGamesResponse) {
    let mut games: Vec<ProfileGame> = response
        .games
        .iter()
        .filter_map(|game| {
            let app_id = game.appid?;
            if app_id <= 0 {
                return None;
            }
            let app_id = app_id as u32;
            let name = game.name.clone().filter(|name| !name.trim().is_empty())?;
            let icon = game.img_icon_url.clone().unwrap_or_default();
            let icon_url = if icon.is_empty() {
                String::new()
            } else {
                format!("https://media.steampowered.com/steamcommunity/public/images/apps/{app_id}/{icon}.jpg")
            };
            Some(ProfileGame {
                app_id,
                name: name.trim().to_string(),
                playtime_minutes: game.playtime_forever.unwrap_or(0).max(0) as u32,
                icon_url,
            })
        })
        .collect();
    games.sort_by(|a, b| {
        b.playtime_minutes
            .cmp(&a.playtime_minutes)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    profile.total_minutes = games.iter().map(|game| game.playtime_minutes).sum();
    profile.game_count = response.game_count.unwrap_or(games.len() as u32).max(games.len() as u32);
    games.truncate(12);
    profile.games = games;
}

fn avatar_from_hash(hash: &[u8]) -> String {
    if hash.is_empty() {
        return String::new();
    }
    format!("https://avatars.steamstatic.com/{}_full.jpg", hex::encode(hash))
}

fn session_message(error: &SessionError) -> String {
    match error {
        SessionError::ServiceMethodFailed { eresult, .. } => {
            format!("Steam refused the request (EResult {eresult}).")
        }
        SessionError::Timeout => "Steam did not answer in time. Try again.".to_string(),
        SessionError::UnexpectedReply { .. } => "Steam sent an unexpected answer. Try again.".to_string(),
        _ => "Connection to Steam was lost. Try again.".to_string(),
    }
}

/// Load the profile of one friend: Community XML over HTTP, then the Steam
/// link details (fallback name and avatar) and the friend's owned games.
/// Returns the profile and whether the session died.
pub async fn fetch_profile(session: &mut LoggedOnSession, friend_id: u64) -> (FriendProfile, bool) {
    let mut profile = FriendProfile {
        friend_id,
        ..FriendProfile::default()
    };
    let mut dead = false;
    let mut had_error: Option<String> = None;

    // Public profile XML: avatar, online state, status message.
    let url = format!("https://steamcommunity.com/profiles/{friend_id}/?xml=1");
    match steam_store::client().get(&url).send().await {
        Ok(response) if response.status().is_success() => {
            if let Ok(body) = response.text().await {
                let xml = parse_profile_xml(&body);
                profile.name = xml.name;
                profile.avatar_url = xml.avatar_url;
                profile.online_state = xml.online_state;
                profile.status_message = xml.status_message;
                profile.privacy = xml.privacy;
                profile.member_since = xml.member_since;
                profile.location = xml.location;
            }
        }
        Ok(_) => {}
        Err(_) => had_error = Some("Could not reach the Steam Community. Check your internet and try again.".to_string()),
    }

    // Steam link details: reliable name, avatar hash and "in game" text.
    let request = CPlayerGetPlayerLinkDetailsRequest { steamids: vec![friend_id] };
    let details = tokio::time::timeout(CALL_TIMEOUT, session.call_service_method("Player.GetPlayerLinkDetails#1", &request)).await;
    match details {
        Ok(Ok(response)) => {
            let response: CPlayerGetPlayerLinkDetailsResponse = response;
            if let Some(account) = response.accounts.first() {
                if let Some(public) = &account.public_data {
                    if profile.name.is_empty() {
                        profile.name = public.persona_name.clone().unwrap_or_default();
                    }
                    if profile.avatar_url.is_empty() {
                        profile.avatar_url = avatar_from_hash(public.sha_digest_avatar.as_deref().unwrap_or(&[]));
                    }
                }
                if let Some(private) = &account.private_data {
                    if profile.online_state.is_empty() {
                        profile.online_state = match private.persona_state.unwrap_or(0) {
                            0 => "offline".to_string(),
                            1 => "online".to_string(),
                            2 => "busy".to_string(),
                            3 => "away".to_string(),
                            4 => "snooze".to_string(),
                            5 => "looking to trade".to_string(),
                            6 => "looking to play".to_string(),
                            _ => String::new(),
                        };
                    }
                    if profile.status_message.is_empty() {
                        let extra = private.game_extra_info.as_deref().unwrap_or("").trim();
                        if !extra.is_empty() {
                            profile.status_message = format!("In game: {extra}");
                        } else if let Some(rich) = private.rich_presence_kv.as_ref().filter(|text| !text.trim().is_empty()) {
                            profile.status_message = rich.lines().next().unwrap_or("").trim().to_string();
                        }
                    }
                }
            }
        }
        Ok(Err(error)) => {
            if crate::library::session_dead(&error) {
                dead = true;
            }
            had_error.get_or_insert_with(|| session_message(&error));
        }
        Err(_) => {
            had_error.get_or_insert_with(|| "Steam did not answer in time. Try again.".to_string());
        }
    }

    // Owned games with hours, when the friend shares them.
    let games_request = CPlayerGetOwnedGamesRequest {
        steamid: Some(friend_id),
        include_appinfo: Some(true),
        include_played_free_games: Some(true),
        appids_filter: Vec::new(),
        include_free_sub: Some(false),
        skip_unvetted_apps: Some(false),
        language: Some("english".to_string()),
        include_extended_appinfo: Some(false),
        include_family_licenses: Some(false),
        include_all_free_games: Some(false),
    };
    let games = tokio::time::timeout(CALL_TIMEOUT, session.call_service_method("Player.GetOwnedGames#1", &games_request)).await;
    match games {
        Ok(Ok(response)) => {
            let response: CPlayerGetOwnedGamesResponse = response;
            apply_owned_games(&mut profile, &response);
            if profile.games.is_empty() {
                profile.note = "This friend does not share their game list, or has no games yet.".to_string();
            }
        }
        Ok(Err(error)) => {
            if crate::library::session_dead(&error) {
                dead = true;
            }
            profile.note = "This friend does not share their game list, or it could not be loaded.".to_string();
            had_error.get_or_insert_with(|| session_message(&error));
        }
        Err(_) => {
            profile.note = "The game list took too long to load. Try again.".to_string();
        }
    }

    if profile.name.is_empty() {
        profile.name = format!("Steam user {}", crate::model::account_id_from_steam_id(friend_id));
    }
    // Only report an error when nothing could be shown at all.
    if profile.note.is_empty() && !profile.games.is_empty() {
        profile.error = None;
    } else if profile.name.starts_with("Steam user ") && profile.avatar_url.is_empty() && profile.games.is_empty() {
        profile.error = had_error.or_else(|| Some("Could not load this profile. Try again.".to_string()));
    }
    (profile, dead)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_profile_xml_fields() {
        let body = r#"<?xml version="1.0"?><profile><steamID64>76561197960287930</steamID64><steamID><![CDATA[Alice & Co]]></steamID><onlineState>online</onlineState><stateMessage><![CDATA[Playing Portal 2]]></stateMessage><privacyState>public</privacyState><avatarFull><![CDATA[https://avatars.example/a_full.jpg]]></avatarFull><memberSince>March 1, 2010</memberSince><location><![CDATA[Belgium]]></location></profile>"#;
        let profile = parse_profile_xml(body);
        assert_eq!(profile.name, "Alice & Co");
        assert_eq!(profile.avatar_url, "https://avatars.example/a_full.jpg");
        assert_eq!(profile.online_state, "online");
        assert_eq!(profile.status_message, "Playing Portal 2");
        assert_eq!(profile.privacy, "public");
        assert_eq!(profile.member_since, "March 1, 2010");
        assert_eq!(profile.location, "Belgium");
        let empty = parse_profile_xml("<response><error><![CDATA[The specified profile could not be found.]]></error></response>");
        assert!(empty.name.is_empty());
    }

    #[test]
    fn owned_games_are_sorted_and_totaled() {
        let response = CPlayerGetOwnedGamesResponse {
            game_count: Some(3),
            games: vec![
                steam_protos::c_player_get_owned_games_response::Game {
                    appid: Some(620),
                    name: Some("Portal 2".to_string()),
                    playtime_forever: Some(120),
                    img_icon_url: Some("abc".to_string()),
                    ..Default::default()
                },
                steam_protos::c_player_get_owned_games_response::Game {
                    appid: Some(440),
                    name: Some("Team Fortress 2".to_string()),
                    playtime_forever: Some(900),
                    ..Default::default()
                },
                steam_protos::c_player_get_owned_games_response::Game {
                    appid: Some(10),
                    name: Some("Hidden test".to_string()),
                    playtime_forever: Some(5),
                    ..Default::default()
                },
            ],
        };
        let mut profile = FriendProfile::default();
        apply_owned_games(&mut profile, &response);
        assert_eq!(profile.games[0].app_id, 440);
        assert_eq!(profile.games[0].playtime_minutes, 900);
        assert_eq!(profile.games[1].icon_url, "https://media.steampowered.com/steamcommunity/public/images/apps/620/abc.jpg");
        assert_eq!(profile.total_minutes, 1025);
        assert_eq!(profile.game_count, 3);
    }
}
