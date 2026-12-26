//! A logged-on CM session: sends the real `CMsgClientLogon` (using the
//! access token `steam-auth` hands out), then gives callers a generic,
//! job-correlated way to talk to the rest of Steam over the same
//! connection - plain message pairs (depot keys, PICS) and the
//! authenticated "service method" RPC style (`ContentServerDirectory`, ...).
//!
//! Every field and framing detail here is cross-checked against SteamKit's
//! `CMClient`/`SteamUser` source, not guessed: `protocol_version = 65580`,
//! `client_os_type` for Windows, and - critically - that `SteamID` and
//! `SessionID` for the rest of the session come from the *envelope header*
//! of the `ClientLogOnResponse` message, not from its body.

use std::collections::VecDeque;
use std::time::Duration;

use prost::Message;
use steam_cm::{
    emsg::{
        K_EMSG_CLIENT_CHANGE_STATUS, K_EMSG_CLIENT_LICENSE_LIST, K_EMSG_CLIENT_LOG_OFF, K_EMSG_CLIENT_LOGON,
        K_EMSG_CLIENT_LOGON_RESPONSE, K_EMSG_MULTI, K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT,
        K_EMSG_SERVICE_METHOD_RESPONSE, K_ERESULT_OK,
    },
    proto_envelope, CmConnection, RecvError,
};
use steam_protos::{
    CMsgClientChangeStatus, CMsgClientLogOff, CMsgClientLogon, CMsgClientLogonResponse, CMsgMulti,
    CMsgProtoBufHeader,
};
use thiserror::Error;

use steam_cm::multi::{self, MultiError};

/// `EOSType::Windows10`, confirmed against SteamKit's `EOSType` enum -
/// good enough for every supported Windows version until the client cares
/// to distinguish them (Steam itself doesn't gate behavior on this).
pub const OS_TYPE_WINDOWS: i32 = 16;

/// `CMsgClientLogon.protocol_version` - a fixed protocol constant
/// (SteamKit's `MsgClientLogon.CurrentProtocol`), not something that varies
/// per client build.
const PROTOCOL_VERSION: u32 = 65580;

/// `EPersonaState::Online` (SteamKit's `EPersonaState` enum) - the value
/// [`LoggedOnSession::set_online`] sends so the account actually shows as
/// online to friends/the Steam app, which a bare `CMsgClientLogon` alone
/// does not do.
const PERSONA_STATE_ONLINE: u32 = 1;

/// One decoded, not-yet-consumed message pulled off the wire (after any
/// `CMsgMulti` batching has been unwrapped).
#[derive(Debug)]
pub struct RawMessage {
    pub emsg: u32,
    pub header: CMsgProtoBufHeader,
    pub body: Vec<u8>,
}

/// What to log on as/with - the pieces `steam-auth`'s flow hands back, plus
/// a couple of client-identity fields Steam expects on every logon.
pub struct LogOnParams<'a> {
    pub account_name: &'a str,
    /// Despite `CMsgClientLogon`'s wire field being named `access_token`,
    /// this must be the **refresh token** from `steam-auth`'s
    /// `PollAuthSessionStatus` (`LoginTokens::refresh_token`), not the
    /// short-lived `access_token` - confirmed directly against Valve's own
    /// SteamKit sample (`Samples/1a.Authentication/Program.cs`), whose
    /// comment reads "we are using RefreshToken for logging on here" right
    /// above `LogOnDetails.AccessToken = pollResponse.RefreshToken`. Sending
    /// the access token here instead is accepted by nothing - CM tears down
    /// the connection right after `CMsgClientLogon` is sent, with no
    /// `ClientLogOnResponse` at all.
    pub refresh_token: &'a str,
    /// The account's full 64-bit SteamID, from `AuthSession::steamid`
    /// (itself `BeginAuthSessionViaCredentials`'s response). Confirmed
    /// against SteamKit's `SteamUser.LogOn`: the header's `steamid` is
    /// populated with this *before* the first `CMsgClientLogon` is ever
    /// sent, not left unset until a response comes back.
    pub steam_id: u64,
    pub cell_id: u32,
    /// Shown to Valve/other sessions as this device's name; purely cosmetic.
    pub machine_name: &'a str,
}

#[derive(Debug, Error)]
pub enum LogOnError {
    #[error(transparent)]
    Send(#[from] steam_cm::framing::FramingError),
    #[error(transparent)]
    Recv(#[from] RecvError),
    #[error(transparent)]
    Envelope(#[from] proto_envelope::EnvelopeError),
    #[error(transparent)]
    Multi(#[from] MultiError),
    #[error("decoding {what} failed: {0}", what = "a logon-related message")]
    Decode(#[from] prost::DecodeError),
    #[error("server's first reply to CMsgClientLogon was EMsg {got}, expected ClientLogOnResponse ({K_EMSG_CLIENT_LOGON_RESPONSE})")]
    UnexpectedReply { got: u32 },
    #[error("logon rejected: EResult {0}")]
    Rejected(i32),
    #[error(transparent)]
    Session(#[from] SessionError),
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error(transparent)]
    Send(#[from] steam_cm::framing::FramingError),
    #[error(transparent)]
    Recv(#[from] RecvError),
    #[error(transparent)]
    Envelope(#[from] proto_envelope::EnvelopeError),
    #[error(transparent)]
    Multi(#[from] MultiError),
    #[error("decoding the response failed: {0}")]
    Decode(#[from] prost::DecodeError),
    #[error("server replied with EMsg {got}, expected {expected}")]
    UnexpectedReply { expected: u32, got: u32 },
    #[error("Steam did not answer in time")]
    Timeout,
    #[error("service method {job_name} failed: EResult {eresult}{}", error_message.as_deref().map(|m| format!(" ({m})")).unwrap_or_default())]
    ServiceMethodFailed {
        job_name: String,
        eresult: i32,
        error_message: Option<String>,
    },
}

/// A CM connection that has completed `CMsgClientLogon` and can now send
/// authenticated requests.
pub struct LoggedOnSession {
    connection: CmConnection,
    pub steam_id: u64,
    session_id: i32,
    /// Messages already pulled off the wire and decoded (including ones
    /// unwrapped out of a `CMsgMulti`) but not yet handed to a caller.
    pending: VecDeque<RawMessage>,
    /// Unsolicited server pushes (friends list, persona state, incoming chat
    /// messages, service notifications) that arrived while a request was
    /// waiting for its own reply. They are kept here for the caller to drain
    /// with [`LoggedOnSession::take_unsolicited`].
    unsolicited: VecDeque<RawMessage>,
}

/// Upper bound on stashed pushes between two drains, so a long download
/// cannot make the queue grow without end.
const MAX_UNSOLICITED: usize = 2048;

/// How long a stats request waits for its (sometimes unlabelled) reply
/// before it gives up, so one lost reply cannot hold the session forever.
const LOOSE_REPLY_TIMEOUT: Duration = Duration::from_secs(20);

impl LoggedOnSession {
    /// Send `CMsgClientLogon` on an already-handshaken [`CmConnection`] and
    /// wait for `ClientLogOnResponse`. On success, also returns any license
    /// list the server happened to batch in with the response (Steam
    /// commonly, but not reliably, sends it in the same `CMsgMulti`) -
    /// an empty `Vec` just means none arrived yet, not that the account has
    /// no licenses; call [`LoggedOnSession::recv_message`] afterwards if a
    /// definite answer is needed.
    pub async fn log_on(
        mut connection: CmConnection,
        params: LogOnParams<'_>,
    ) -> Result<(Self, Vec<steam_protos::c_msg_client_license_list::License>), LogOnError> {
        let job_id = connection.next_job_id();

        // Deliberately not sent: `machine_id`. SteamKit populates it via
        // `HardwareUtils.GetMachineID()`, a specific binary KeyValues blob
        // of SHA1-hashed hardware identifiers (BIOS serial, MAC address,
        // ...) that anti-abuse systems expect - not something to fabricate
        // with placeholder bytes. Confirmed not required for a normal
        // logon to succeed; revisit if a later phase needs VAC-trusted
        // sessions.
        let request = CMsgClientLogon {
            protocol_version: Some(PROTOCOL_VERSION),
            cell_id: Some(params.cell_id),
            client_language: Some("english".to_string()),
            client_os_type: Some(OS_TYPE_WINDOWS as u32),
            should_remember_password: Some(true),
            supports_rate_limit_response: Some(true),
            // SteamKit's LogOn() sets chat_mode = 2 (the current unified
            // chat system) whenever it's not the default; steam-vent's own
            // logon unconditionally sends the same value.
            chat_mode: Some(2),
            client_supplied_steam_id: Some(params.steam_id),
            account_name: Some(params.account_name.to_string()),
            access_token: Some(params.refresh_token.to_string()),
            machine_name: Some(params.machine_name.to_string()),
            ..Default::default()
        };
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(params.steam_id),
            client_sessionid: Some(0),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(K_EMSG_CLIENT_LOGON, &header, &request.encode_to_vec());
        connection.send_encrypted(&packet).await?;

        let mut session = Self {
            connection,
            steam_id: 0,
            session_id: 0,
            pending: VecDeque::new(),
            unsolicited: VecDeque::new(),
        };

        let mut licenses = Vec::new();
        loop {
            let msg = session.recv_message().await?;
            match msg.emsg {
                K_EMSG_CLIENT_LOGON_RESPONSE => {
                    let response = CMsgClientLogonResponse::decode(msg.body.as_slice())?;
                    let eresult = response.eresult.unwrap_or(0);
                    if eresult != K_ERESULT_OK as i32 {
                        return Err(LogOnError::Rejected(eresult));
                    }
                    // Confirmed against SteamKit's CMClient: SteamID and
                    // SessionID for the rest of the connection come from
                    // *this message's envelope header*, not its body.
                    session.steam_id = msg.header.steamid.unwrap_or(0);
                    session.session_id = msg.header.client_sessionid.unwrap_or(0);

                    // Opportunistically grab anything already queued from
                    // the same batch (e.g. the license list, if the server
                    // bundled it into the same CMsgMulti as the logon
                    // response) without blocking on more network traffic.
                    while let Some(extra) = session.pending.pop_front() {
                        if extra.emsg == K_EMSG_CLIENT_LICENSE_LIST {
                            if let Ok(list) =
                                steam_protos::CMsgClientLicenseList::decode(extra.body.as_slice())
                            {
                                licenses = list.licenses;
                            }
                        } else {
                            session.stash(extra);
                        }
                    }
                    return Ok((session, licenses));
                }
                // Anything else this early (heartbeats, unsolicited pushes)
                // is simply not relevant to completing logon.
                _ => continue,
            }
        }
    }

    /// Pull the next decoded message, transparently unwrapping any
    /// `CMsgMulti` batches (recursively - a sub-message can itself be
    /// another Multi) and serving already-queued messages before touching
    /// the network again.
    pub async fn recv_message(&mut self) -> Result<RawMessage, SessionError> {
        loop {
            if let Some(msg) = self.pending.pop_front() {
                return Ok(msg);
            }
            let payload = self.connection.recv_decrypted().await?;
            self.decode_and_queue(&payload)?;
        }
    }

    fn decode_and_queue(&mut self, payload: &[u8]) -> Result<(), SessionError> {
        let envelope = match proto_envelope::decode(payload) {
            Ok(envelope) => envelope,
            // Steam sometimes pushes old struct-format messages without the
            // protobuf flag (seen live right after logon: EMsg 798,
            // k_EMsgClientUpdateGuestPassesList). This client has no use for
            // them, so skip them instead of failing the logon or request.
            Err(proto_envelope::EnvelopeError::NotProtobuf { .. }) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if envelope.emsg == K_EMSG_MULTI {
            let multi_msg = CMsgMulti::decode(envelope.body)?;
            let sub_packets = multi::unwrap(
                &multi_msg.message_body.unwrap_or_default(),
                multi_msg.size_unzipped.unwrap_or(0),
            )?;
            for sub in sub_packets {
                self.decode_and_queue(&sub)?;
            }
        } else {
            self.pending.push_back(RawMessage {
                emsg: envelope.emsg,
                header: envelope.header,
                body: envelope.body.to_vec(),
            });
        }
        Ok(())
    }

    /// Keep an unsolicited push for the caller, with a bound on how many
    /// are held between two drains.
    fn stash(&mut self, message: RawMessage) {
        if self.unsolicited.len() >= MAX_UNSOLICITED {
            self.unsolicited.pop_front();
        }
        self.unsolicited.push_back(message);
    }

    /// Take every unsolicited push collected since the last call (friends
    /// list, persona state, incoming chat messages, ...).
    pub fn take_unsolicited(&mut self) -> Vec<RawMessage> {
        self.unsolicited.drain(..).collect()
    }

    /// Send a plain protobuf message one-way (no reply expected), e.g.
    /// `CMsgClientRequestFriendData` or `CMsgClientChangeStatus`. The server
    /// answers with unsolicited pushes, collected by [`Self::take_unsolicited`].
    pub async fn send_message<Req>(&mut self, emsg: u32, request: &Req) -> Result<(), SessionError>
    where
        Req: Message,
    {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(emsg, &header, &request.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;
        Ok(())
    }

    /// Send a plain (non-service-method) protobuf message that expects a
    /// single job-correlated reply - the pattern `ClientGetDepotDecryptionKey`
    /// and the PICS product-info request/response both use.
    pub async fn call_message<Req, Resp>(
        &mut self,
        request_emsg: u32,
        response_emsg: u32,
        request: &Req,
    ) -> Result<Resp, SessionError>
    where
        Req: Message,
        Resp: Message + Default,
    {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(request_emsg, &header, &request.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;

        loop {
            let msg = self.recv_message().await?;
            if msg.header.jobid_target != Some(job_id) {
                self.stash(msg);
                continue;
            }
            if msg.emsg != response_emsg {
                return Err(SessionError::UnexpectedReply {
                    expected: response_emsg,
                    got: msg.emsg,
                });
            }
            return Ok(Resp::decode(msg.body.as_slice())?);
        }
    }

    /// Like [`Self::call_message`], but for replies that Steam sometimes
    /// sends without the job id (user stats replies come back that way).
    /// `matches` decides whether an unlabelled reply belongs to this request;
    /// a reply with a different job id is always kept for later. The
    /// optional `routing_appid` tells Steam which app the request is for.
    pub async fn call_message_loose<Req, Resp>(
        &mut self,
        request_emsg: u32,
        response_emsg: u32,
        routing_appid: Option<u32>,
        request: &Req,
        matches: impl Fn(&Resp) -> bool,
    ) -> Result<Resp, SessionError>
    where
        Req: Message,
        Resp: Message + Default,
    {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            routing_appid,
            ..Default::default()
        };
        let packet = proto_envelope::encode(request_emsg, &header, &request.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;

        let wait = async {
            loop {
                let msg = self.recv_message().await?;
                let labelled = msg.header.jobid_target == Some(job_id);
                if msg.header.jobid_target.is_some() && !labelled {
                    self.stash(msg);
                    continue;
                }
                if msg.emsg != response_emsg {
                    if labelled {
                        return Err(SessionError::UnexpectedReply {
                            expected: response_emsg,
                            got: msg.emsg,
                        });
                    }
                    self.stash(msg);
                    continue;
                }
                let response = Resp::decode(msg.body.as_slice())?;
                if labelled || matches(&response) {
                    return Ok(response);
                }
                self.stash(msg);
            }
        };
        match tokio::time::timeout(LOOSE_REPLY_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => Err(SessionError::Timeout),
        }
    }

    /// Send a plain protobuf message whose job can legitimately produce
    /// *more than one* job-correlated reply before it's done - PICS product
    /// info being the motivating case (`CMsgClientPICSProductInfoResponse`
    /// carries its own `response_pending` flag, and SteamKit's
    /// `SteamApps.PICSGetProductInfo` keeps collecting replies for the same
    /// job id via `AsyncJobMultiple` until one arrives with
    /// `response_pending == false` - confirmed in `SteamApps.cs`/
    /// `Callbacks.cs`). `more_pending` inspects each decoded response and
    /// returns whether to keep waiting for another one on the same job.
    pub async fn call_message_multi<Req, Resp>(
        &mut self,
        request_emsg: u32,
        response_emsg: u32,
        request: &Req,
        mut more_pending: impl FnMut(&Resp) -> bool,
    ) -> Result<Vec<Resp>, SessionError>
    where
        Req: Message,
        Resp: Message + Default,
    {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(request_emsg, &header, &request.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;

        let mut responses = Vec::new();
        loop {
            let msg = self.recv_message().await?;
            if msg.header.jobid_target != Some(job_id) {
                self.stash(msg);
                continue;
            }
            if msg.emsg != response_emsg {
                return Err(SessionError::UnexpectedReply {
                    expected: response_emsg,
                    got: msg.emsg,
                });
            }
            let response = Resp::decode(msg.body.as_slice())?;
            let keep_waiting = more_pending(&response);
            responses.push(response);
            if !keep_waiting {
                return Ok(responses);
            }
        }
    }

    /// End the session on Steam: send the real `CMsgClientLogOff` message.
    /// The server ends the session and closes the connection. This is
    /// best-effort: a network error just means the connection is gone.
    pub async fn log_off(&mut self) -> Result<(), SessionError> {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(K_EMSG_CLIENT_LOG_OFF, &header, &CMsgClientLogOff {}.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;
        Ok(())
    }

    /// Tell Steam the account is online. A bare `CMsgClientLogon` only
    /// opens the session - friends/the Steam app still see the account as
    /// Offline until this is sent, exactly as the real client does right
    /// after logon. Fire-and-forget: Steam does not reply to this message.
    pub async fn set_online(&mut self) -> Result<(), SessionError> {
        let header = CMsgProtoBufHeader {
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let body = CMsgClientChangeStatus {
            persona_state: Some(PERSONA_STATE_ONLINE),
            persona_set_by_user: Some(true),
            ..Default::default()
        };
        let packet = proto_envelope::encode(K_EMSG_CLIENT_CHANGE_STATUS, &header, &body.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;
        Ok(())
    }

    /// Call an authenticated "service method" (`ContentServerDirectory.*`
    /// and friends) - the logged-on sibling of
    /// `CmConnection::call_service_method_unauthed`.
    pub async fn call_service_method<Req, Resp>(
        &mut self,
        job_name: &str,
        request: &Req,
    ) -> Result<Resp, SessionError>
    where
        Req: Message,
        Resp: Message + Default,
    {
        let job_id = self.connection.next_job_id();
        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            target_job_name: Some(job_name.to_string()),
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let packet = proto_envelope::encode(
            K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT,
            &header,
            &request.encode_to_vec(),
        );
        self.connection.send_encrypted(&packet).await?;

        loop {
            let msg = self.recv_message().await?;
            if msg.header.jobid_target != Some(job_id) {
                self.stash(msg);
                continue;
            }
            if msg.emsg != K_EMSG_SERVICE_METHOD_RESPONSE {
                return Err(SessionError::UnexpectedReply {
                    expected: K_EMSG_SERVICE_METHOD_RESPONSE,
                    got: msg.emsg,
                });
            }
            let eresult = msg.header.eresult.unwrap_or(K_ERESULT_OK as i32);
            if eresult != K_ERESULT_OK as i32 {
                return Err(SessionError::ServiceMethodFailed {
                    job_name: job_name.to_string(),
                    eresult,
                    error_message: msg.header.error_message.clone(),
                });
            }
            return Ok(Resp::decode(msg.body.as_slice())?);
        }
    }
}
