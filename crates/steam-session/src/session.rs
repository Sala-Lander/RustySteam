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

pub const OS_TYPE_WINDOWS: i32 = 16;

const PROTOCOL_VERSION: u32 = 65580;

const PERSONA_STATE_ONLINE: u32 = 1;

#[derive(Debug)]
pub struct RawMessage {
    pub emsg: u32,
    pub header: CMsgProtoBufHeader,
    pub body: Vec<u8>,
}

pub struct LogOnParams<'a> {
    pub account_name: &'a str,

    pub refresh_token: &'a str,

    pub steam_id: u64,
    pub cell_id: u32,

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

pub struct LoggedOnSession {
    connection: CmConnection,
    pub steam_id: u64,
    session_id: i32,

    pending: VecDeque<RawMessage>,

    unsolicited: VecDeque<RawMessage>,
}

const MAX_UNSOLICITED: usize = 2048;

const LOOSE_REPLY_TIMEOUT: Duration = Duration::from_secs(20);

const SERVICE_CALL_TIMEOUT: Duration = Duration::from_secs(30);

impl LoggedOnSession {

    pub async fn log_on(
        mut connection: CmConnection,
        params: LogOnParams<'_>,
    ) -> Result<(Self, Vec<steam_protos::c_msg_client_license_list::License>), LogOnError> {
        let job_id = connection.next_job_id();

        let request = CMsgClientLogon {
            protocol_version: Some(PROTOCOL_VERSION),
            cell_id: Some(params.cell_id),
            client_language: Some("english".to_string()),
            client_os_type: Some(OS_TYPE_WINDOWS as u32),
            should_remember_password: Some(true),
            supports_rate_limit_response: Some(true),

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

                    session.steam_id = msg.header.steamid.unwrap_or(0);
                    session.session_id = msg.header.client_sessionid.unwrap_or(0);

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

                _ => continue,
            }
        }
    }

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

    fn stash(&mut self, message: RawMessage) {
        if self.unsolicited.len() >= MAX_UNSOLICITED {
            self.unsolicited.pop_front();
        }
        self.unsolicited.push_back(message);
    }

    pub fn take_unsolicited(&mut self) -> Vec<RawMessage> {
        self.unsolicited.drain(..).collect()
    }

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
        let wait = async {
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
        };
        match tokio::time::timeout(SERVICE_CALL_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => Err(SessionError::Timeout),
        }
    }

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
        let wait = async {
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
        };
        match tokio::time::timeout(SERVICE_CALL_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => Err(SessionError::Timeout),
        }
    }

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

    pub async fn set_online(&mut self) -> Result<(), SessionError> {
        self.set_presence(PERSONA_STATE_ONLINE).await
    }

    pub async fn set_presence(&mut self, persona_state: u32) -> Result<(), SessionError> {
        let header = CMsgProtoBufHeader {
            steamid: Some(self.steam_id),
            client_sessionid: Some(self.session_id),
            realm: Some(1),
            ..Default::default()
        };
        let body = CMsgClientChangeStatus {
            persona_state: Some(persona_state),
            persona_set_by_user: Some(true),
            ..Default::default()
        };
        let packet = proto_envelope::encode(K_EMSG_CLIENT_CHANGE_STATUS, &header, &body.encode_to_vec());
        self.connection.send_encrypted(&packet).await?;
        Ok(())
    }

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
        let wait = async {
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
        };
        match tokio::time::timeout(SERVICE_CALL_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => Err(SessionError::Timeout),
        }
    }
}
