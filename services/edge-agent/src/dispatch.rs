//! Maps gateway frames to backend gRPC calls. See docs/protocol/edge-protocol.md.
//!
//! The authenticated `user_id` / `device_id` always come from the gateway's
//! session, never from fields inside the client's own frame.

use std::collections::{HashMap, HashSet};

use proto::{
    common::v1::{Error, ErrorCode},
    conversations::v1 as conv,
    edge::v1::{
        AuthOutcome, EdgeFrame, ForwardRequest, GatewayFrame, PushDelivery, edge_frame,
        gateway_frame,
    },
    identity::v1 as ident,
    keys::v1 as keys,
    messaging::v1 as msg,
    wire::v1::{self as wire, client_frame, server_frame},
};
use tokio::sync::mpsc;
use tonic::{Code, Status};

use std::sync::Arc;

use crate::{
    backends::Backends,
    ratelimit::{Kind, Limiter},
};

#[derive(Clone)]
pub struct Dispatcher {
    backends: Backends,
    limits: Arc<Limiter>,
}

type Pushes = mpsc::Sender<EdgeFrame>;

impl Dispatcher {
    pub fn new(backends: Backends) -> Self {
        Self {
            backends,
            limits: Arc::new(Limiter::new()),
        }
    }

    /// Returns the reply for request frames, or `None` for fire-and-forget events.
    /// `pushes` carries unsolicited frames back to this connection's gateway.
    pub async fn handle(&self, frame: GatewayFrame, pushes: Pushes) -> Option<EdgeFrame> {
        use gateway_frame::Body;
        let correlation_id = frame.correlation_id;
        let result = match frame.body? {
            Body::AuthBegin(m) => self.auth_begin(m).await,
            Body::AuthFinish(m) => self.auth_finish(m).await,
            Body::ResumeSession(m) => self.resume(m).await,
            Body::Forward(f) => self.forward(f, &pushes).await,
            Body::DeviceConnected(d) => {
                tracing::info!(device_id = %d.device_id, "device connected");
                tokio::spawn(self.clone().drain_mailbox(d.device_id, pushes));
                return None;
            }
            Body::DeviceDisconnected(d) => {
                tracing::info!(device_id = %d.device_id, "device disconnected");
                return None;
            }
        };
        let body = match result {
            Ok(body) => body,
            Err(status) => edge_frame::Body::Error(to_error(&status)),
        };
        Some(EdgeFrame {
            correlation_id,
            body: Some(body),
        })
    }

    // ---- authentication ---------------------------------------------------

    async fn auth_begin(&self, m: proto::edge::v1::AuthBegin) -> Result<edge_frame::Body, Status> {
        let r = self
            .backends
            .identity
            .clone()
            .begin_auth(ident::BeginAuthRequest {
                username: m.username,
                device_id: m.device_id,
            })
            .await?
            .into_inner();
        Ok(edge_frame::Body::AuthChallenge(
            proto::edge::v1::AuthChallengeIssued {
                challenge_id: r.challenge_id,
                nonce: r.nonce,
                expires_at: r.expires_at,
            },
        ))
    }

    async fn auth_finish(
        &self,
        m: proto::edge::v1::AuthFinish,
    ) -> Result<edge_frame::Body, Status> {
        let r = self
            .backends
            .identity
            .clone()
            .finish_auth(ident::FinishAuthRequest {
                challenge_id: m.challenge_id,
                signature: m.signature,
            })
            .await?
            .into_inner();
        Ok(edge_frame::Body::AuthOutcome(AuthOutcome {
            ok: true,
            user_id: r.user_id,
            device_id: r.device_id,
            session_token: r.session_token,
            session_expires_at: r.expires_at,
        }))
    }

    async fn resume(&self, m: proto::edge::v1::ResumeSession) -> Result<edge_frame::Body, Status> {
        let r = self
            .backends
            .identity
            .clone()
            .resume_session(ident::ResumeSessionRequest {
                session_token: m.session_token.clone(),
                device_id: m.device_id,
            })
            .await?
            .into_inner();
        Ok(edge_frame::Body::AuthOutcome(AuthOutcome {
            ok: true,
            user_id: r.user_id,
            device_id: r.device_id,
            session_token: m.session_token,
            session_expires_at: r.expires_at,
        }))
    }

    // ---- authenticated requests --------------------------------------------

    async fn forward(
        &self,
        f: ForwardRequest,
        pushes: &Pushes,
    ) -> Result<edge_frame::Body, Status> {
        let frame = f
            .frame
            .ok_or_else(|| Status::invalid_argument("missing frame"))?;
        let body = frame
            .body
            .ok_or_else(|| Status::invalid_argument("empty frame"))?;
        let (user, device) = (f.user_id, f.device_id);
        let authed = !user.is_empty() && !device.is_empty();

        use client_frame::Body;
        let kind = match &body {
            Body::SendMessage(_) => Some(Kind::Send),
            Body::FetchPrekeyBundles(_) => Some(Kind::FetchKeys),
            Body::UploadPrekeys(_) => Some(Kind::UploadKeys),
            Body::OpenDirectConversation(_) => Some(Kind::OpenChat),
            Body::ListConversations(_) => Some(Kind::ListChats),
            Body::DeleteAccount(_) => Some(Kind::DeleteAccount),
            _ => None,
        };
        if let (true, Some(kind)) = (authed, kind) {
            self.limits.check(&user, kind)?;
        }
        let reply = match body {
            Body::RegisterAccount(r) if !authed => self.register(r).await?,
            Body::RegisterAccount(_) => {
                return Err(Status::failed_precondition("already logged in"));
            }
            _ if !authed => return Err(Status::unauthenticated("log in first")),
            Body::SendMessage(m) => self.send_message(&user, &device, m, pushes).await?,
            Body::Ack(m) => self.ack(&device, m).await?,
            Body::UploadPrekeys(m) => self.upload_prekeys(&user, &device, m).await?,
            Body::FetchPrekeyBundles(m) => self.fetch_bundles(&user, m).await?,
            Body::OpenDirectConversation(m) => self.open_direct(&user, m).await?,
            Body::ListConversations(_) => self.list_conversations(&user).await?,
            Body::DeleteAccount(m) => self.delete_account(&user, m).await?,
            Body::Hello(_) | Body::AuthResponse(_) | Body::Resume(_) | Body::Ping(_) => {
                return Err(Status::invalid_argument("not a forwardable request"));
            }
        };
        Ok(edge_frame::Body::Response(wire::ServerFrame {
            request_id: 0,
            body: Some(reply),
        }))
    }

    async fn register(&self, r: wire::RegisterAccount) -> Result<server_frame::Body, Status> {
        let out = self
            .backends
            .identity
            .clone()
            .register_account(ident::RegisterAccountRequest {
                username: r.username,
                device_name: r.device_name,
                registration_id: r.registration_id,
                identity_key: r.identity_key,
                proof_of_possession: r.proof_of_possession,
            })
            .await?
            .into_inner();
        Ok(server_frame::Body::RegisterResult(wire::RegisterResult {
            user_id: out.user_id,
            device_id: out.device_id,
        }))
    }

    async fn send_message(
        &self,
        user: &str,
        device: &str,
        m: wire::SendMessage,
        pushes: &Pushes,
    ) -> Result<server_frame::Body, Status> {
        // 1. The sender must be in the conversation.
        let members: HashSet<String> = self
            .backends
            .conversations
            .clone()
            .list_members(conv::ListMembersRequest {
                conversation_id: m.conversation_id.clone(),
            })
            .await?
            .into_inner()
            .user_ids
            .into_iter()
            .collect();
        if !members.contains(user) {
            return Err(Status::permission_denied(
                "not a member of that conversation",
            ));
        }

        // 2. Every addressed device must belong to a member of the conversation.
        let mut devices_of: HashMap<&str, HashSet<String>> = HashMap::new();
        for env in &m.envelopes {
            if !members.contains(&env.recipient_user_id) {
                return Err(Status::permission_denied(
                    "recipient is not in that conversation",
                ));
            }
            if !devices_of.contains_key(env.recipient_user_id.as_str()) {
                let list = self
                    .backends
                    .identity
                    .clone()
                    .list_devices(ident::ListDevicesRequest {
                        user_id: env.recipient_user_id.clone(),
                    })
                    .await?
                    .into_inner();
                devices_of.insert(
                    &env.recipient_user_id,
                    list.devices.into_iter().map(|d| d.device_id).collect(),
                );
            }
            if !devices_of[env.recipient_user_id.as_str()].contains(&env.recipient_device_id) {
                return Err(Status::permission_denied(
                    "device does not belong to that user",
                ));
            }
        }

        // 3. Store, then push to whoever is connected. Offline devices keep it in the mailbox.
        let stored = self
            .backends
            .messaging
            .clone()
            .submit_message(msg::SubmitMessageRequest {
                sender_user_id: user.to_owned(),
                sender_device_id: device.to_owned(),
                conversation_id: m.conversation_id,
                client_message_id: m.client_message_id,
                envelopes: m.envelopes,
            })
            .await?
            .into_inner();
        for envelope in stored.deliveries {
            let push = PushDelivery {
                device_id: envelope.recipient_device_id.clone(),
                envelope: Some(envelope),
            };
            let _ = pushes
                .send(EdgeFrame {
                    correlation_id: 0,
                    body: Some(edge_frame::Body::Push(push)),
                })
                .await;
        }
        Ok(server_frame::Body::SendResult(wire::SendResult {
            message_id: stored.message_id,
            server_seq: stored.server_seq,
            server_time: stored.server_time,
        }))
    }

    async fn ack(&self, device: &str, m: wire::AckMessages) -> Result<server_frame::Body, Status> {
        let out = self
            .backends
            .messaging
            .clone()
            .ack(msg::AckRequest {
                device_id: device.to_owned(),
                message_ids: m.message_ids,
            })
            .await?
            .into_inner();
        Ok(server_frame::Body::AckResult(wire::AckResult {
            acked: out.deleted,
        }))
    }

    async fn upload_prekeys(
        &self,
        user: &str,
        device: &str,
        m: wire::UploadPrekeys,
    ) -> Result<server_frame::Body, Status> {
        let out = self
            .backends
            .keys
            .clone()
            .upload_prekeys(keys::UploadPrekeysRequest {
                user_id: user.to_owned(),
                device_id: device.to_owned(),
                signed_prekey: m.signed_prekey,
                one_time_prekeys: m.one_time_prekeys,
            })
            .await?
            .into_inner();
        Ok(server_frame::Body::UploadPrekeysResult(
            wire::UploadPrekeysResult {
                one_time_prekeys_remaining: out.one_time_prekeys_remaining,
            },
        ))
    }

    async fn fetch_bundles(
        &self,
        user: &str,
        m: wire::FetchPrekeyBundles,
    ) -> Result<server_frame::Body, Status> {
        let list = self
            .backends
            .identity
            .clone()
            .list_devices(ident::ListDevicesRequest {
                user_id: m.user_id.clone(),
            })
            .await?
            .into_inner();
        let devices = list
            .devices
            .into_iter()
            .map(|d| keys::DeviceIdentity {
                device_id: d.device_id,
                registration_id: d.registration_id,
                identity_key: d.identity_key,
            })
            .collect();
        let out = self
            .backends
            .keys
            .clone()
            .fetch_prekey_bundles(keys::FetchPrekeyBundlesRequest {
                target_user_id: m.user_id,
                requester_user_id: user.to_owned(),
                devices,
            })
            .await?
            .into_inner();
        Ok(server_frame::Body::PrekeyBundles(wire::PrekeyBundles {
            bundles: out.bundles,
        }))
    }

    async fn open_direct(
        &self,
        user: &str,
        m: wire::OpenDirectConversation,
    ) -> Result<server_frame::Body, Status> {
        let peer = self
            .backends
            .identity
            .clone()
            .lookup_user(ident::LookupUserRequest {
                username: m.peer_username,
                user_id: String::new(),
            })
            .await?
            .into_inner();
        let out = self
            .backends
            .conversations
            .clone()
            .get_or_create_direct(conv::GetOrCreateDirectRequest {
                user_id: user.to_owned(),
                peer_user_id: peer.user_id.clone(),
            })
            .await?
            .into_inner();
        let conversation = out
            .conversation
            .ok_or_else(|| Status::internal("missing conversation"))?;
        Ok(server_frame::Body::DirectConversation(
            wire::DirectConversation {
                conversation_id: conversation.conversation_id,
                peer_user_id: peer.user_id,
            },
        ))
    }

    async fn list_conversations(&self, user: &str) -> Result<server_frame::Body, Status> {
        let list = self
            .backends
            .conversations
            .clone()
            .list_conversations(conv::ListConversationsRequest {
                user_id: user.to_owned(),
            })
            .await?
            .into_inner();
        let mut names: HashMap<String, String> = HashMap::new();
        let mut summaries = Vec::new();
        for c in list.conversations {
            let mut usernames = Vec::with_capacity(c.member_user_ids.len());
            for id in &c.member_user_ids {
                if !names.contains_key(id) {
                    let found = self
                        .backends
                        .identity
                        .clone()
                        .lookup_user(ident::LookupUserRequest {
                            username: String::new(),
                            user_id: id.clone(),
                        })
                        .await?
                        .into_inner();
                    names.insert(id.clone(), found.username);
                }
                usernames.push(names[id].clone());
            }
            summaries.push(wire::ConversationSummary {
                conversation_id: c.conversation_id,
                member_user_ids: c.member_user_ids,
                member_usernames: usernames,
            });
        }
        Ok(server_frame::Body::Conversations(wire::Conversations {
            conversations: summaries,
        }))
    }

    /// Removes every trace of an account the services hold, identity last so a failure part way
    /// leaves an account that can log in and try again.
    async fn delete_account(
        &self,
        user: &str,
        m: wire::DeleteAccount,
    ) -> Result<server_frame::Body, Status> {
        let me = self
            .backends
            .identity
            .clone()
            .lookup_user(ident::LookupUserRequest {
                username: String::new(),
                user_id: user.to_owned(),
            })
            .await?
            .into_inner();
        if me.username != m.confirm_username {
            return Err(Status::invalid_argument(
                "type your own username to confirm",
            ));
        }
        let devices = self
            .backends
            .identity
            .clone()
            .list_devices(ident::ListDevicesRequest {
                user_id: user.to_owned(),
            })
            .await?
            .into_inner()
            .devices;
        for d in &devices {
            self.backends
                .keys
                .clone()
                .delete_device_keys(keys::DeleteDeviceKeysRequest {
                    device_id: d.device_id.clone(),
                })
                .await?;
            self.backends
                .messaging
                .clone()
                .purge_device(msg::PurgeDeviceRequest {
                    device_id: d.device_id.clone(),
                })
                .await?;
        }
        self.backends
            .conversations
            .clone()
            .leave_all(conv::LeaveAllRequest {
                user_id: user.to_owned(),
            })
            .await?;
        self.backends
            .identity
            .clone()
            .delete_account(ident::DeleteAccountRequest {
                user_id: user.to_owned(),
            })
            .await?;
        Ok(server_frame::Body::AccountDeleted(wire::AccountDeleted {}))
    }

    // ---- mailbox drain ----------------------------------------------------------

    /// Pushes everything queued for a device that just connected. The client
    /// acks as it processes, which deletes the rows; unacked rows are sent again
    /// on the next connect (at-least-once).
    async fn drain_mailbox(self, device_id: String, pushes: Pushes) {
        let mut after = String::new();
        loop {
            let page = match self
                .backends
                .messaging
                .clone()
                .fetch_pending(msg::FetchPendingRequest {
                    device_id: device_id.clone(),
                    after_message_id: after.clone(),
                    limit: 100,
                })
                .await
            {
                Ok(page) => page.into_inner(),
                Err(status) => {
                    tracing::warn!(%device_id, error = %status, "mailbox drain failed");
                    return;
                }
            };
            for envelope in page.envelopes {
                after = envelope.message_id.clone();
                let push = PushDelivery {
                    device_id: device_id.clone(),
                    envelope: Some(envelope),
                };
                if pushes
                    .send(EdgeFrame {
                        correlation_id: 0,
                        body: Some(edge_frame::Body::Push(push)),
                    })
                    .await
                    .is_err()
                {
                    return; // gateway went away
                }
            }
            if !page.has_more {
                return;
            }
        }
    }
}

/// Backend status to the client-facing error. Internal details never leak.
fn to_error(status: &Status) -> Error {
    let code = match status.code() {
        Code::InvalidArgument | Code::FailedPrecondition => ErrorCode::InvalidArgument,
        Code::Unauthenticated => ErrorCode::Unauthenticated,
        Code::PermissionDenied => ErrorCode::PermissionDenied,
        Code::NotFound => ErrorCode::NotFound,
        Code::AlreadyExists => ErrorCode::AlreadyExists,
        Code::ResourceExhausted => ErrorCode::RateLimited,
        Code::OutOfRange => ErrorCode::PayloadTooLarge,
        Code::Unavailable | Code::DeadlineExceeded => ErrorCode::Unavailable,
        Code::Unimplemented => ErrorCode::NotImplemented,
        _ => ErrorCode::Internal,
    };
    let message = if code == ErrorCode::Internal {
        "internal error".to_owned()
    } else {
        status.message().to_owned()
    };
    Error {
        code: code as i32,
        message,
    }
}
