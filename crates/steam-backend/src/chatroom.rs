//! Group chat over the Steam `ChatRoom` service.
//!
//! * `GetMyChatRoomGroups`: the groups the account is in.
//! * `CreateChatRoomGroup` with invitees: make a new group.
//! * `JoinChatRoomGroup` + `GetChatRoomGroupState` + `GetMessageHistory`:
//!   open a group and read its members and recent messages.
//! * `SendChatMessage`: post a message.
//! * `InviteFriendToChatRoomGroup` / `LeaveChatRoomGroup`.
//!
//! Incoming messages and changes arrive as `ChatRoomClient` notifications on
//! the CM connection; `SocialState` turns them into the group list.

use std::time::Duration;

use steam_protos::{
    CChatRoomCreateChatRoomGroupRequest, CChatRoomCreateChatRoomGroupResponse, CChatRoomGetChatRoomGroupStateRequest,
    CChatRoomGetChatRoomGroupStateResponse, CChatRoomGetMessageHistoryRequest, CChatRoomGetMessageHistoryResponse,
    CChatRoomGetMyChatRoomGroupsRequest, CChatRoomGetMyChatRoomGroupsResponse, CChatRoomGroupState,
    CChatRoomInviteFriendToChatRoomGroupRequest, CChatRoomInviteFriendToChatRoomGroupResponse, CChatRoomJoinChatRoomGroupRequest,
    CChatRoomJoinChatRoomGroupResponse, CChatRoomLeaveChatRoomGroupRequest, CChatRoomLeaveChatRoomGroupResponse,
    CChatRoomSendChatMessageRequest, CChatRoomSendChatMessageResponse,
};
use steam_session::{LoggedOnSession, SessionError};
use steam_store::clean_text;

use crate::model::{account_id_from_steam_id, steam_id_from_account, GroupChat, GroupChatMessage, GroupMember};

const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const HISTORY_COUNT: u32 = 50;

async fn call<Req: prost::Message, Resp: prost::Message + Default>(
    session: &mut LoggedOnSession,
    method: &str,
    request: &Req,
) -> Result<Resp, SessionError> {
    match tokio::time::timeout(CALL_TIMEOUT, session.call_service_method(method, request)).await {
        Ok(result) => result,
        Err(_) => Err(SessionError::Timeout),
    }
}

fn member_from_account(account_id: u32) -> GroupMember {
    let steam_id = steam_id_from_account(account_id);
    GroupMember {
        steam_id,
        name: format!("Steam user {account_id}"),
        presence: crate::model::FriendPresence::Offline,
        game_name: String::new(),
    }
}

fn group_from_state(state: &CChatRoomGroupState, messages: Vec<GroupChatMessage>) -> GroupChat {
    let header = state.header_state.clone().unwrap_or_default();
    let mut chat_id = state.default_chat_id.unwrap_or(0);
    if chat_id == 0 {
        chat_id = state.chat_rooms.iter().filter_map(|room| room.chat_id).find(|id| *id != 0).unwrap_or(0);
    }
    let mut members: Vec<GroupMember> = Vec::new();
    for member in &state.members {
        let Some(account_id) = member.accountid.filter(|id| *id != 0) else {
            continue;
        };
        if members.iter().any(|existing| existing.steam_id == steam_id_from_account(account_id)) {
            continue;
        }
        members.push(member_from_account(account_id));
    }
    GroupChat {
        id: header.chat_group_id.unwrap_or(0),
        name: header.chat_name.unwrap_or_default(),
        chat_id,
        members,
        messages,
        unread: 0,
        loaded: true,
    }
}

fn messages_from_history(
    my_steam_id: u64,
    response: &CChatRoomGetMessageHistoryResponse,
) -> Vec<GroupChatMessage> {
    let my_account = account_id_from_steam_id(my_steam_id);
    response
        .messages
        .iter()
        .filter(|message| !message.deleted.unwrap_or(false))
        .filter_map(|message| {
            let text = clean_text(message.message.as_deref().unwrap_or(""));
            if text.is_empty() {
                return None;
            }
            let sender = message.sender.unwrap_or(0);
            Some(GroupChatMessage {
                from_me: sender == my_account,
                sender_id: if sender == 0 {
                    0
                } else {
                    steam_id_from_account(sender)
                },
                sender_name: String::new(),
                timestamp: message.server_timestamp.unwrap_or(0),
                ordinal: message.ordinal.unwrap_or(0),
                text,
            })
        })
        .collect()
}

async fn fetch_state(session: &mut LoggedOnSession, group_id: u64) -> Result<CChatRoomGroupState, SessionError> {
    let request = CChatRoomGetChatRoomGroupStateRequest {
        chat_group_id: Some(group_id),
    };
    let response: CChatRoomGetChatRoomGroupStateResponse =
        call(session, "ChatRoom.GetChatRoomGroupState#1", &request).await?;
    response.state.ok_or(SessionError::ServiceMethodFailed {
        job_name: "ChatRoom.GetChatRoomGroupState#1".to_string(),
        eresult: 2,
        error_message: Some("Steam gave an empty group state".to_string()),
    })
}

async fn fetch_history(
    session: &mut LoggedOnSession,
    group_id: u64,
    chat_id: u64,
) -> Result<CChatRoomGetMessageHistoryResponse, SessionError> {
    let request = CChatRoomGetMessageHistoryRequest {
        chat_group_id: Some(group_id),
        chat_id: Some(chat_id),
        max_count: Some(HISTORY_COUNT),
        ..Default::default()
    };
    call(session, "ChatRoom.GetMessageHistory#1", &request).await
}

/// The group chats the account is a member of.
pub async fn fetch_my_groups(session: &mut LoggedOnSession) -> Result<Vec<GroupChat>, SessionError> {
    let request = CChatRoomGetMyChatRoomGroupsRequest {};
    let response: CChatRoomGetMyChatRoomGroupsResponse =
        call(session, "ChatRoom.GetMyChatRoomGroups#1", &request).await?;
    let mut groups: Vec<GroupChat> = Vec::new();
    for pair in &response.chat_room_groups {
        let Some(summary) = &pair.group_summary else {
            continue;
        };
        let Some(id) = summary.chat_group_id.filter(|id| *id != 0) else {
            continue;
        };
        if groups.iter().any(|group| group.id == id) {
            continue;
        }
        groups.push(GroupChat {
            id,
            name: summary.chat_group_name.clone().unwrap_or_default(),
            chat_id: summary.default_chat_id.unwrap_or(0),
            members: Vec::new(),
            messages: Vec::new(),
            unread: 0,
            loaded: false,
        });
    }
    groups.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    Ok(groups)
}

/// Make a new group chat and invite the given friends into it.
pub async fn create_group(
    session: &mut LoggedOnSession,
    name: &str,
    friends: &[u64],
) -> Result<GroupChat, SessionError> {
    let request = CChatRoomCreateChatRoomGroupRequest {
        steamid_partner: None,
        steamid_invited: None,
        name: Some(name.to_string()),
        steamid_invitees: friends.iter().copied().filter(|id| *id != 0).collect(),
        watching_broadcast_accountid: None,
        watching_broadcast_channel_id: None,
    };
    let response: CChatRoomCreateChatRoomGroupResponse =
        call(session, "ChatRoom.CreateChatRoomGroup#1", &request).await?;
    let group_id = response.chat_group_id.unwrap_or(0);
    if group_id == 0 {
        return Err(SessionError::ServiceMethodFailed {
            job_name: "ChatRoom.CreateChatRoomGroup#1".to_string(),
            eresult: 2,
            error_message: Some("Steam gave an empty group id".to_string()),
        });
    }
    let state = match fetch_state(session, group_id).await {
        Ok(state) => state,
        Err(_) => response.state.unwrap_or_default(),
    };
    let mut group = group_from_state(&state, Vec::new());
    group.id = group_id;
    if group.name.trim().is_empty() {
        group.name = name.to_string();
    }
    Ok(group)
}

/// Join (if needed) and open one group chat: members and recent messages.
pub async fn open_group(session: &mut LoggedOnSession, my_steam_id: u64, group_id: u64) -> Result<GroupChat, SessionError> {
    let join = CChatRoomJoinChatRoomGroupRequest {
        chat_group_id: Some(group_id),
        invite_code: None,
        chat_id: Some(0),
    };
    // Joining an existing group can answer that we are already a member; the
    // state call below still works in that case.
    let joined: Result<CChatRoomJoinChatRoomGroupResponse, SessionError> =
        call(session, "ChatRoom.JoinChatRoomGroup#1", &join).await;
    let state = match fetch_state(session, group_id).await {
        Ok(state) => state,
        Err(error) => {
            if let Ok(joined) = joined {
                if let Some(state) = joined.state {
                    state
                } else {
                    return Err(error);
                }
            } else {
                return Err(error);
            }
        }
    };
    let mut group = group_from_state(&state, Vec::new());
    group.id = group_id;
    if group.chat_id != 0 && !group.name.is_empty() {
        if let Ok(history) = fetch_history(session, group_id, group.chat_id).await {
            let messages = messages_from_history(my_steam_id, &history);
            if !messages.is_empty() {
                group.messages = messages;
            }
        }
    }
    Ok(group)
}

/// Send a message in the default text channel of a group chat.
pub async fn send_group_message(
    session: &mut LoggedOnSession,
    my_steam_id: u64,
    group_id: u64,
    chat_id: u64,
    text: &str,
) -> Result<GroupChatMessage, SessionError> {
    let request = CChatRoomSendChatMessageRequest {
        chat_group_id: Some(group_id),
        chat_id: Some(chat_id),
        message: Some(text.to_string()),
        echo_to_sender: Some(false),
    };
    let response: CChatRoomSendChatMessageResponse =
        call(session, "ChatRoom.SendChatMessage#1", &request).await?;
    let stored = response
        .modified_message
        .filter(|value| !value.is_empty())
        .or(response.message_without_bb_code.filter(|value| !value.is_empty()))
        .unwrap_or_else(|| text.to_string());
    Ok(GroupChatMessage {
        from_me: true,
        sender_id: my_steam_id,
        sender_name: String::new(),
        timestamp: response.server_timestamp.unwrap_or(0),
        ordinal: response.ordinal.unwrap_or(0),
        text: stored,
    })
}

/// Invite a friend into a group chat.
pub async fn invite_friend(session: &mut LoggedOnSession, group_id: u64, friend_id: u64) -> Result<(), SessionError> {
    let request = CChatRoomInviteFriendToChatRoomGroupRequest {
        chat_group_id: Some(group_id),
        steamid: Some(friend_id),
        chat_id: Some(0),
        skip_friendsui_check: Some(true),
    };
    let _: CChatRoomInviteFriendToChatRoomGroupResponse =
        call(session, "ChatRoom.InviteFriendToChatRoomGroup#1", &request).await?;
    Ok(())
}

/// Leave a group chat.
pub async fn leave_group(session: &mut LoggedOnSession, group_id: u64) -> Result<(), SessionError> {
    let request = CChatRoomLeaveChatRoomGroupRequest {
        chat_group_id: Some(group_id),
    };
    let _: CChatRoomLeaveChatRoomGroupResponse = call(session, "ChatRoom.LeaveChatRoomGroup#1", &request).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_state_gives_name_members_and_chat_id() {
        let state = CChatRoomGroupState {
            header_state: Some(steam_protos::CChatRoomGroupHeaderState {
                chat_group_id: Some(77),
                chat_name: Some("Portal fans".to_string()),
                ..Default::default()
            }),
            members: vec![
                steam_protos::CChatRoomMember { accountid: Some(11), ..Default::default() },
                steam_protos::CChatRoomMember { accountid: Some(11), ..Default::default() },
                steam_protos::CChatRoomMember { accountid: Some(22), ..Default::default() },
            ],
            default_chat_id: Some(500),
            ..Default::default()
        };
        let group = group_from_state(&state, Vec::new());
        assert_eq!(group.id, 77);
        assert_eq!(group.name, "Portal fans");
        assert_eq!(group.chat_id, 500);
        assert_eq!(group.members.len(), 2);
        assert_eq!(group.members[0].steam_id, 76_561_197_960_265_728 + 11);
        assert!(group.loaded);
    }

    #[test]
    fn history_marks_own_messages_and_cleans_text() {
        let my_id = 76_561_197_960_265_728 + 11;
        let response = CChatRoomGetMessageHistoryResponse {
            messages: vec![
                steam_protos::c_chat_room_get_message_history_response::ChatMessage {
                    sender: Some(11),
                    server_timestamp: Some(100),
                    message: Some("[b]hi[/b] all".to_string()),
                    ordinal: Some(1),
                    ..Default::default()
                },
                steam_protos::c_chat_room_get_message_history_response::ChatMessage {
                    sender: Some(22),
                    server_timestamp: Some(101),
                    message: Some("hello".to_string()),
                    ordinal: Some(2),
                    ..Default::default()
                },
                steam_protos::c_chat_room_get_message_history_response::ChatMessage {
                    sender: Some(22),
                    deleted: Some(true),
                    ..Default::default()
                },
            ],
            more_available: Some(false),
        };
        let messages = messages_from_history(my_id, &response);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].from_me);
        assert_eq!(messages[0].text, "hi all");
        assert!(!messages[1].from_me);
        assert_eq!(messages[1].sender_id, 76_561_197_960_265_728 + 22);
    }
}
