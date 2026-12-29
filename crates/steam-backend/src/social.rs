use super::*;

impl Actor {

    pub(crate) fn start_next_chat(&mut self) {
        if self.chat_task.is_some() || self.pending_chat.is_empty() || self.session_held() {
            return;
        }
        let Some(session) = self.session.take() else {
            return;
        };
        let Some(job) = self.pending_chat.pop_front() else {
            self.session = Some(session);
            return;
        };
        let my_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.chat_task = Some(Box::pin(run_chat_job(session, my_id, job)));
    }

    pub(crate) async fn on_chat_open(&mut self, friend_id: u64) {
        let mut changed = self.social.open(friend_id);
        if self.pending_chat.iter().any(|job| matches!(job, ChatJob::Open(id) if *id == friend_id)) {
            changed = false;
        } else {
            if self.pending_chat.len() < 64 {
                self.pending_chat.push_back(ChatJob::Open(friend_id));
            }
        }
        if changed {
            self.emit_friends().await;
        }
        self.start_next_chat();
    }

    pub(crate) async fn on_chat_send(&mut self, friend_id: u64, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() || self.pending_chat.len() >= 64 {
            return;
        }
        self.pending_chat.push_back(ChatJob::Send(friend_id, text));
        self.start_next_chat();
    }

    pub(crate) async fn on_chat_end(&mut self, end: ChatEnd) {
        self.chat_task = None;
        self.apply_pushes(end.pushes);
        if end.dead || end.session.is_none() {
            self.session = None;
            self.on_dead_connection();
        } else if let Some(session) = end.session {
            self.session = Some(session);
        }
        match end.outcome {
            ChatOutcome::Opened { friend_id, messages } => self.social.set_history(friend_id, messages),
            ChatOutcome::Sent { friend_id, message } => self.social.add_outgoing(friend_id, message),
            ChatOutcome::Failed { friend_id, message } => {
                self.emit(Event::ChatFailed { friend_id, message }).await;
            }
            ChatOutcome::Profile(profile) => self.emit(Event::Profile(profile)).await,
            ChatOutcome::Blocked { friend_id, blocked, failed } => {
                if failed.is_none() {
                    self.social.mark_blocked(friend_id, blocked, None);
                }
                self.emit(Event::Blocked { friend_id, blocked, failed }).await;
            }
            ChatOutcome::Groups(groups) => {
                self.social.set_groups(groups);
            }
            ChatOutcome::GroupOpened(group) => {
                let group_id = group.id;
                self.social.open_group(group_id);
                self.social.apply_group(*group);
            }
            ChatOutcome::GroupSent { group_id, message } => {
                self.social.add_group_message(group_id, message);
            }
            ChatOutcome::GroupInvited { group_id, failed } => {
                if let Some(message) = failed {
                    self.emit(Event::GroupFailed { group_id: Some(group_id), message }).await;
                }
            }
            ChatOutcome::GroupLeft { group_id, failed } => {
                match failed {
                    Some(message) => {
                        self.emit(Event::GroupFailed { group_id: Some(group_id), message }).await;
                    }
                    None => {
                        self.social.remove_group(group_id);
                    }
                }
            }
            ChatOutcome::GroupFailed { group_id, message } => {
                self.emit(Event::GroupFailed { group_id, message }).await;
            }
        }
        self.emit_friends().await;
        self.resume_pending().await;
    }

    pub(crate) fn queue_chat_job(&mut self, job: ChatJob) {
        if self.pending_chat.len() < 64 {
            self.pending_chat.push_back(job);
        }
        self.start_next_chat();
    }

    pub(crate) fn start_social_poll(&mut self) {
        if self.social_task.is_some() || self.session_held() {
            return;
        }
        let Some(session) = self.session.take() else {
            return;
        };
        self.last_social_poll = Instant::now();
        let name = self.account.as_ref().map(|account| account.persona_name.clone()).unwrap_or_default();
        let want_status = self.social.want_status;
        let want_persona = self.social.want_persona;
        let friend_ids = self.social.friend_ids();
        let my_steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        let avatar_ids = self.social.missing_avatar_ids(my_steam_id, 64);
        let persona_state = self.presence.steam_state();
        self.social.want_status = false;
        self.social.want_persona = false;
        self.social_task = Some(Box::pin(run_social_poll(
            session,
            name,
            persona_state,
            want_status,
            want_persona,
            friend_ids,
            avatar_ids,
        )));
    }

    pub(crate) async fn on_social_end(&mut self, end: SocialEnd) {
        self.social_task = None;
        self.last_social_poll = Instant::now();
        let mut changed = self.apply_pushes(end.pushes);
        if self.social.apply_avatars(&end.avatars) {
            changed = true;
        }
        if let Ok(sessions) = &end.result {
            if self.social.apply_active_sessions(sessions) {
                changed = true;
            }
        }
        if end.want_status && !end.status_sent {
            self.social.want_status = true;
        }
        if end.want_persona && !end.persona_sent {
            self.social.want_persona = true;
        }
        match end.session {
            Some(session) => self.session = Some(session),
            None => self.on_dead_connection(),
        }
        if changed {
            self.emit_friends().await;
        }
        self.resume_pending().await;
    }
}

pub(crate) type SocialFuture = Pin<Box<dyn Future<Output = SocialEnd> + Send>>;

pub(crate) type ChatFuture = Pin<Box<dyn Future<Output = ChatEnd> + Send>>;

pub(crate) struct SocialEnd {
    session: Option<LoggedOnSession>,
    result: Result<Vec<ActiveSession>, SessionError>,
    pushes: Vec<RawMessage>,
    avatars: HashMap<u64, String>,
    want_status: bool,
    want_persona: bool,
    status_sent: bool,
    persona_sent: bool,
}

pub(crate) enum ChatJob {
    Open(u64),
    Send(u64, String),
    Profile(u64),
    Block { friend_id: u64, unblock: bool },
    GroupList,
    GroupCreate { name: String, friends: Vec<u64> },
    GroupOpen(u64),
    GroupSend { group_id: u64, chat_id: u64, text: String },
    GroupInvite { group_id: u64, friend_id: u64 },
    GroupLeave(u64),
}

pub(crate) enum ChatOutcome {
    Opened { friend_id: u64, messages: Vec<ChatMessage> },
    Sent { friend_id: u64, message: ChatMessage },
    Failed { friend_id: u64, message: String },
    Profile(Box<FriendProfile>),
    Blocked { friend_id: u64, blocked: bool, failed: Option<String> },
    Groups(Vec<GroupChat>),
    GroupOpened(Box<GroupChat>),
    GroupSent { group_id: u64, message: GroupChatMessage },
    GroupInvited { group_id: u64, failed: Option<String> },
    GroupLeft { group_id: u64, failed: Option<String> },
    GroupFailed { group_id: Option<u64>, message: String },
}

pub(crate) struct ChatEnd {
    session: Option<LoggedOnSession>,
    outcome: ChatOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

pub(crate) async fn run_social_poll(
    mut session: LoggedOnSession,
    name: String,
    persona_state: u32,
    want_status: bool,
    want_persona: bool,
    friend_ids: Vec<u64>,
    avatar_ids: Vec<u64>,
) -> SocialEnd {
    let mut result: Result<Vec<ActiveSession>, SessionError> = Ok(Vec::new());
    let mut avatars = HashMap::new();
    let mut status_sent = false;
    let mut persona_sent = false;
    if want_status {
        match friends::set_status(&mut session, &name, persona_state).await {
            Ok(()) => status_sent = true,
            Err(error) => result = Err(error),
        }
    }
    if result.is_ok() {
        match friends::fetch_active_sessions(&mut session).await {
            Ok(sessions) => result = Ok(sessions),
            Err(error) => result = Err(error),
        }
    }
    if result.is_ok() && want_persona {
        match friends::request_friend_data(&mut session, &friend_ids).await {
            Ok(()) => persona_sent = true,
            Err(error) => result = Err(error),
        }
    }
    if result.is_ok() && !avatar_ids.is_empty() {
        match profile::fetch_avatar_urls(&mut session, &avatar_ids).await {
            Ok(found) => avatars = found,
            Err(error) => {
                if library::session_dead(&error) {
                    result = Err(error);
                }
            }
        }
    }
    let dead = matches!(&result, Err(error) if library::session_dead(error));
    let pushes = session.take_unsolicited();
    SocialEnd {
        session: if dead { None } else { Some(session) },
        result,
        pushes,
        avatars,
        want_status,
        want_persona,
        status_sent,
        persona_sent,
    }
}

pub(crate) fn chat_failed(job: &ChatJob, message: String) -> ChatOutcome {
    match job {
        ChatJob::Open(friend_id) | ChatJob::Send(friend_id, _) | ChatJob::Profile(friend_id) => {
            ChatOutcome::Failed { friend_id: *friend_id, message }
        }
        ChatJob::Block { friend_id, unblock } => ChatOutcome::Blocked {
            friend_id: *friend_id,
            blocked: !*unblock,
            failed: Some(message),
        },
        ChatJob::GroupList => ChatOutcome::GroupFailed { group_id: None, message },
        ChatJob::GroupCreate { .. } => ChatOutcome::GroupFailed { group_id: None, message },
        ChatJob::GroupOpen(group_id) => ChatOutcome::GroupFailed { group_id: Some(*group_id), message },
        ChatJob::GroupSend { group_id, .. } => ChatOutcome::GroupFailed { group_id: Some(*group_id), message },
        ChatJob::GroupInvite { group_id, .. } => ChatOutcome::GroupInvited {
            group_id: *group_id,
            failed: Some(message),
        },
        ChatJob::GroupLeave(group_id) => ChatOutcome::GroupLeft { group_id: *group_id, failed: Some(message) },
    }
}

pub(crate) async fn run_chat_job(mut session: LoggedOnSession, my_id: u64, job: ChatJob) -> ChatEnd {
    let mut dead = false;
    let outcome = match &job {
        ChatJob::Open(friend_id) => match friends::load_recent_messages(&mut session, my_id, *friend_id).await {
            Ok(messages) => ChatOutcome::Opened { friend_id: *friend_id, messages },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::Send(friend_id, text) => match friends::send_message(&mut session, *friend_id, text).await {
            Ok(message) => ChatOutcome::Sent { friend_id: *friend_id, message },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::Profile(friend_id) => {
            let (profile, profile_dead) = profile::fetch_profile(&mut session, *friend_id).await;
            dead = profile_dead;
            ChatOutcome::Profile(Box::new(profile))
        }
        ChatJob::Block { friend_id, unblock } => match friends::ignore_friend(&mut session, *friend_id, *unblock).await {
            Ok(()) => ChatOutcome::Blocked { friend_id: *friend_id, blocked: !*unblock, failed: None },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupList => match chatroom::fetch_my_groups(&mut session).await {
            Ok(groups) => ChatOutcome::Groups(groups),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupCreate { name, friends } => match chatroom::create_group(&mut session, name, friends).await {
            Ok(group) => ChatOutcome::GroupOpened(Box::new(group)),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupOpen(group_id) => match chatroom::open_group(&mut session, my_id, *group_id).await {
            Ok(group) => ChatOutcome::GroupOpened(Box::new(group)),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupSend { group_id, chat_id, text } => {
            let chat = if *chat_id != 0 { *chat_id } else { *group_id };
            match chatroom::send_group_message(&mut session, my_id, *group_id, chat, text).await {
                Ok(message) => ChatOutcome::GroupSent { group_id: *group_id, message },
                Err(error) => {
                    dead = library::session_dead(&error);
                    chat_failed(&job, chat_error(&error))
                }
            }
        }
        ChatJob::GroupInvite { group_id, friend_id } => {
            match chatroom::invite_friend(&mut session, *group_id, *friend_id).await {
                Ok(()) => ChatOutcome::GroupInvited { group_id: *group_id, failed: None },
                Err(error) => {
                    dead = library::session_dead(&error);
                    chat_failed(&job, chat_error(&error))
                }
            }
        }
        ChatJob::GroupLeave(group_id) => match chatroom::leave_group(&mut session, *group_id).await {
            Ok(()) => ChatOutcome::GroupLeft { group_id: *group_id, failed: None },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
    };
    let pushes = session.take_unsolicited();
    ChatEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
    }
}

pub(crate) fn chat_error(error: &SessionError) -> String {
    match error {
        SessionError::ServiceMethodFailed { eresult, .. } => match eresult {
            15 | 21 => "Steam blocked this message. The friend may only accept messages from friends.".to_string(),
            _ => format!("Steam could not handle this chat message (error {eresult})."),
        },
        _ => "Lost the connection to Steam. Check your internet.".to_string(),
    }
}
