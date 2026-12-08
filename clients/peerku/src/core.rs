//! Client logic: registration, login, sessions, sending and receiving.
//! No UI code lives here, so the TUI and the headless commands share it.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, anyhow, bail};
use e2ee::{IdentityKeyPair, Incoming, OneTimePreKey, PreKeyBundle, Session, SignedPreKey};
use proto::{
    common::v1::{DeviceEnvelope, EnvelopeType, OneTimePrekey, SignedPrekey},
    wire::v1::{self as wire, ProtocolVersion, client_frame, server_frame},
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    net::{Connection, NetError, NetEvent},
    store::{Account, ChatMessage, Conv, Delivery, State, Store, Verified},
};

const ONE_TIME_PREKEYS: u32 = 100;
const REFILL_BELOW: u32 = 20;
const REFILL_COUNT: u32 = 80;

#[derive(Clone)]
pub struct Config {
    pub server: String,
    pub ca: PathBuf,
}

/// What the UI needs to know happened.
#[derive(Debug)]
pub enum Event {
    Connected,
    Disconnected,
    Status(String),
    Error(String),
    Message { conv_id: String, msg_id: String },
    Conversations,
}

/// Where a contact stands with their safety number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Unverified,
    Verified,
    Changed,
}

/// A failure in words a person can act on (DESIGN.md, Copywriting).
pub fn user_error(e: &anyhow::Error) -> String {
    match e.downcast_ref::<NetError>() {
        Some(NetError::Server {
            code: proto::common::v1::ErrorCode::Internal,
            ..
        }) => "something went wrong on the server, try again".to_owned(),
        Some(NetError::Server { message, .. }) => message.clone(),
        Some(NetError::Closed | NetError::Timeout) => UNREACHABLE.to_owned(),
        None => {
            let text = format!("{e:#}");
            if text == "not connected" || text.starts_with("cannot reach") {
                UNREACHABLE.to_owned()
            } else {
                text
            }
        }
    }
}

pub const UNREACHABLE: &str = "can't reach the server";

/// Records a device's identity key. Returns true when it differs from what was known before (a
/// new key, or a new device for someone we already had keys for). The first key of a contact is
/// trusted as seen; a change clears a verification.
fn note_identity(state: &mut State, user_id: &str, device_id: &str, key: [u8; 32]) -> bool {
    let peer = state.peers.entry(user_id.to_owned()).or_default();
    match peer.identity_keys.get(device_id) {
        Some(known) if *known == key => false,
        None if peer.identity_keys.is_empty() => {
            peer.identity_keys.insert(device_id.to_owned(), key);
            false
        }
        _ => {
            peer.identity_keys.insert(device_id.to_owned(), key);
            if peer.verified.take().is_some() {
                peer.key_changed = true;
            }
            true
        }
    }
}

/// The decrypted body of a message.
#[derive(Serialize, Deserialize)]
struct Payload {
    v: u8,
    body: String,
    ts: i64,
}

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    store: Mutex<Store>,
    cfg: Config,
    conn: tokio::sync::Mutex<Option<Arc<Connection>>>,
    events: mpsc::UnboundedSender<Event>,
}

/// Makes untrusted text safe to print: control characters (including ESC, so no
/// terminal escape sequences) become U+FFFD, tabs become spaces, and Unicode
/// bidirectional overrides, which can make text read in a different order than
/// it was written, are replaced as well. Newlines are kept.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => '\n',
            '\t' => ' ',
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' => {
                '\u{FFFD}'
            }
            c if c.is_control() => '\u{FFFD}',
            c => c,
        })
        .collect()
}

/// Pings every 30s so the gateway (idle limit 120s) and HAProxy keep a quiet session open. Ends with
/// the connection.
async fn keepalive(conn: Arc<Connection>) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    tick.tick().await;
    loop {
        tick.tick().await;
        if conn
            .request(client_frame::Body::Ping(wire::Ping {}))
            .await
            .is_err()
        {
            return;
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn auth_message(challenge_id: &str, nonce: &[u8]) -> Vec<u8> {
    [
        b"peerku-auth-v1\0".as_slice(),
        challenge_id.as_bytes(),
        b"\0",
        nonce,
    ]
    .concat()
}

fn array32(bytes: &[u8], what: &str) -> anyhow::Result<[u8; 32]> {
    bytes
        .try_into()
        .map_err(|_| anyhow!("{what} has the wrong length"))
}

impl Client {
    pub fn open(
        profile_dir: &std::path::Path,
        cfg: Config,
    ) -> anyhow::Result<(Self, mpsc::UnboundedReceiver<Event>)> {
        let (events, rx) = mpsc::unbounded_channel();
        let store = Store::open(profile_dir)?;
        let inner = Inner {
            store: Mutex::new(store),
            cfg,
            conn: tokio::sync::Mutex::new(None),
            events,
        };
        Ok((
            Self {
                inner: Arc::new(inner),
            },
            rx,
        ))
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.inner.store.lock().expect("store lock")
    }

    fn emit(&self, event: Event) {
        let _ = self.inner.events.send(event);
    }

    // ---- read access for the UI ----------------------------------------------

    pub fn username(&self) -> Option<String> {
        self.store()
            .state
            .account
            .as_ref()
            .map(|a| a.username.clone())
    }

    pub fn conversations(&self) -> Vec<Conv> {
        let mut list: Vec<_> = self.store().state.conversations.values().cloned().collect();
        list.sort_by(|a, b| a.peer_username.cmp(&b.peer_username));
        list
    }

    pub fn history(&self, conv_id: &str) -> Vec<ChatMessage> {
        self.store()
            .state
            .messages
            .get(conv_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn trust(&self, peer_user_id: &str) -> Trust {
        match self.store().state.peers.get(peer_user_id) {
            Some(p) if p.key_changed => Trust::Changed,
            Some(p) if p.verified.is_some() => Trust::Verified,
            _ => Trust::Unverified,
        }
    }

    /// When the contact was marked verified, in Unix milliseconds.
    pub fn verified_at(&self, peer_user_id: &str) -> Option<i64> {
        self.store()
            .state
            .peers
            .get(peer_user_id)?
            .verified
            .as_ref()
            .map(|v| v.at)
    }

    /// The 60 digit safety number with the other person in a conversation. Fetches their keys
    /// first if we have never exchanged a message.
    pub async fn safety_number(&self, conv_id: &str) -> anyhow::Result<String> {
        let conv = self
            .store()
            .state
            .conversations
            .get(conv_id)
            .cloned()
            .context("unknown conversation")?;
        let known = self
            .store()
            .state
            .peers
            .get(&conv.peer_user_id)
            .is_some_and(|p| !p.identity_keys.is_empty());
        if !known {
            let conn = self.conn().await?;
            self.ensure_sessions(&conn, &conv.peer_user_id).await?;
        }
        let store = self.store();
        let account = store.state.account.as_ref().expect("account");
        let peer = store
            .state
            .peers
            .get(&conv.peer_user_id)
            .context("no keys for that contact")?;
        let theirs: Vec<[u8; 32]> = peer.identity_keys.values().copied().collect();
        Ok(e2ee::safety_number(
            &[account.identity.public()],
            &account.username,
            &theirs,
            &conv.peer_username,
        ))
    }

    /// Marks the contact verified at the safety number the person compared.
    pub fn mark_verified(&self, conv_id: &str, number: &str) -> anyhow::Result<()> {
        let mut store = self.store();
        let peer_id = store
            .state
            .conversations
            .get(conv_id)
            .context("unknown conversation")?
            .peer_user_id
            .clone();
        let peer = store
            .state
            .peers
            .get_mut(&peer_id)
            .context("no keys for that contact")?;
        peer.verified = Some(Verified {
            number: number.to_owned(),
            at: now_ms(),
        });
        peer.key_changed = false;
        store.save()
    }

    /// Deletes the account on the server, then this profile's file. `confirm` must be the username.
    pub async fn delete_account(&self, confirm: &str) -> anyhow::Result<()> {
        let conn = self.conn().await?;
        let reply = conn
            .request(client_frame::Body::DeleteAccount(wire::DeleteAccount {
                confirm_username: confirm.to_owned(),
            }))
            .await?;
        if !matches!(reply, server_frame::Body::AccountDeleted(_)) {
            bail!("unexpected reply");
        }
        self.store().destroy()
    }

    /// Adds Peerku's own warning line to the conversation with a contact whose key changed.
    fn warn_key_changed(&self, peer_user_id: &str) -> anyhow::Result<()> {
        let found = {
            let store = self.store();
            store
                .state
                .conversations
                .values()
                .find(|c| c.peer_user_id == peer_user_id)
                .map(|c| (c.id.clone(), c.peer_username.clone()))
        };
        let Some((conv_id, name)) = found else {
            return Ok(());
        };
        let id = Uuid::new_v4().to_string();
        self.push_message(
            &conv_id,
            ChatMessage {
                id: id.clone(),
                client_message_id: id,
                from_me: false,
                sender: String::new(),
                text: format!("@{name}'s safety number changed. Verify it again before you trust new messages."),
                ts: now_ms(),
                seq: 0,
                state: Delivery::Received,
                system: true,
            },
        )
    }

    // ---- connecting --------------------------------------------------------------

    /// Connects, registers `register_as` first when there is no account yet,
    /// logs in with the device key and syncs prekeys. Returns the node codename.
    pub async fn connect(&self, register_as: Option<&str>) -> anyhow::Result<String> {
        let (net_tx, net_rx) = mpsc::unbounded_channel();
        let conn = Arc::new(
            Connection::connect(&self.inner.cfg.server, &self.inner.cfg.ca, net_tx).await?,
        );

        if self.store().state.account.is_none() {
            let name =
                register_as.ok_or_else(|| anyhow!("no account yet: register a username first"))?;
            self.register(&conn, name).await?;
        }

        let (username, device_id, identity) = {
            let store = self.store();
            let a = store.state.account.as_ref().expect("account exists");
            (a.username.clone(), a.device_id.clone(), a.identity.clone())
        };
        let hello = wire::ClientHello {
            protocol_version: ProtocolVersion::ProtocolVersion1 as i32,
            username,
            device_id,
            client_agent: format!("peerku-cli {}", env!("CARGO_PKG_VERSION")),
        };
        let mut frames = conn.request_n(client_frame::Body::Hello(hello), 2).await?;
        let (server_frame::Body::Hello(server), server_frame::Body::AuthChallenge(challenge)) =
            (frames.remove(0), frames.remove(0))
        else {
            bail!("unexpected handshake reply");
        };
        let signature = identity.sign(&auth_message(&challenge.challenge_id, &challenge.nonce));
        let reply = conn
            .request(client_frame::Body::AuthResponse(wire::AuthResponse {
                challenge_id: challenge.challenge_id,
                signature,
            }))
            .await?;
        if !matches!(reply, server_frame::Body::AuthResult(_)) {
            bail!("unexpected login reply");
        }

        *self.inner.conn.lock().await = Some(conn.clone());
        tokio::spawn(self.clone().pump(net_rx));
        tokio::spawn(keepalive(conn.clone()));

        self.sync_prekeys(&conn).await?;
        self.refresh_conversations().await?;
        self.emit(Event::Connected);
        Ok(server.node)
    }

    async fn register(&self, conn: &Connection, username: &str) -> anyhow::Result<()> {
        if !(3..=32).contains(&username.len())
            || !username
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            bail!("usernames are 3 to 32 characters of a-z, 0-9 and _");
        }
        let identity = IdentityKeyPair::generate();
        let registration_id = 1 + OsRng.next_u32() % 16380;
        let proof =
            identity.sign(&[b"peerku-register-v1\0".as_slice(), username.as_bytes()].concat());
        let reply = conn
            .request(client_frame::Body::RegisterAccount(wire::RegisterAccount {
                username: username.to_owned(),
                device_name: std::env::var("HOSTNAME").unwrap_or_else(|_| "terminal".into()),
                registration_id,
                identity_key: identity.public().to_vec(),
                proof_of_possession: proof,
            }))
            .await?;
        let server_frame::Body::RegisterResult(done) = reply else {
            bail!("unexpected registration reply")
        };

        let signed_prekey = SignedPreKey::generate(&identity, 1);
        let one_time = (1..=ONE_TIME_PREKEYS)
            .map(|id| (id, OneTimePreKey::generate(id)))
            .collect();
        let mut store = self.store();
        store.state.account = Some(Account {
            username: username.to_owned(),
            user_id: done.user_id,
            device_id: done.device_id,
            registration_id,
            identity,
            signed_prekey,
            signed_prekey_at: now_ms(),
            retired_signed_prekeys: Vec::new(),
            one_time,
            next_one_time_id: ONE_TIME_PREKEYS + 1,
            prekeys_uploaded: false,
        });
        store.save()
    }

    async fn conn(&self) -> anyhow::Result<Arc<Connection>> {
        self.inner
            .conn
            .lock()
            .await
            .clone()
            .ok_or_else(|| anyhow!("not connected"))
    }

    /// Uploads the signed prekey (and the first batch of one-time prekeys),
    /// and tops the one-time prekeys up when the server is running low.
    async fn sync_prekeys(&self, conn: &Connection) -> anyhow::Result<()> {
        self.rotate_signed_prekey()?;
        let (first, signed, batch) = {
            let store = self.store();
            let a = store.state.account.as_ref().expect("account exists");
            let batch: Vec<_> = if a.prekeys_uploaded {
                Vec::new()
            } else {
                a.one_time.values().cloned().collect()
            };
            (!a.prekeys_uploaded, a.signed_prekey.clone(), batch)
        };
        let remaining = self.upload(conn, &signed, &batch).await?;
        if first {
            let mut store = self.store();
            store
                .state
                .account
                .as_mut()
                .expect("account exists")
                .prekeys_uploaded = true;
            store.save()?;
        }
        if remaining < REFILL_BELOW {
            let fresh = {
                let mut store = self.store();
                let a = store.state.account.as_mut().expect("account exists");
                let start = a.next_one_time_id;
                a.next_one_time_id += REFILL_COUNT;
                let fresh: Vec<_> = (start..start + REFILL_COUNT)
                    .map(OneTimePreKey::generate)
                    .collect();
                for k in &fresh {
                    a.one_time.insert(k.id, k.clone());
                }
                store.save()?;
                fresh
            };
            self.upload(conn, &signed, &fresh).await?;
        }
        Ok(())
    }

    /// Makes a new signed prekey once a week; the old one is kept for 30 days for first messages
    /// that were already addressed to it. The next upload replaces it on the server.
    fn rotate_signed_prekey(&self) -> anyhow::Result<()> {
        const WEEK: i64 = 7 * 24 * 3600 * 1000;
        const KEEP: i64 = 30 * 24 * 3600 * 1000;
        let now = now_ms();
        let mut store = self.store();
        let a = store.state.account.as_mut().expect("account exists");
        a.retired_signed_prekeys.retain(|(at, _)| now - at < KEEP);
        if now - a.signed_prekey_at < WEEK {
            return Ok(());
        }
        let next = SignedPreKey::generate(&a.identity, a.signed_prekey.id.wrapping_add(1).max(1));
        let old = std::mem::replace(&mut a.signed_prekey, next);
        a.retired_signed_prekeys.push((now, old));
        a.signed_prekey_at = now;
        store.save()
    }

    async fn upload(
        &self,
        conn: &Connection,
        signed: &SignedPreKey,
        one_time: &[OneTimePreKey],
    ) -> anyhow::Result<u32> {
        let reply = conn
            .request(client_frame::Body::UploadPrekeys(wire::UploadPrekeys {
                signed_prekey: Some(SignedPrekey {
                    key_id: signed.id,
                    public_key: signed.public.to_vec(),
                    signature: signed.signature.clone(),
                }),
                one_time_prekeys: one_time
                    .iter()
                    .map(|k| OneTimePrekey {
                        key_id: k.id,
                        public_key: k.public.to_vec(),
                    })
                    .collect(),
            }))
            .await?;
        match reply {
            server_frame::Body::UploadPrekeysResult(r) => Ok(r.one_time_prekeys_remaining),
            _ => bail!("unexpected prekey upload reply"),
        }
    }

    async fn pump(self, mut events: mpsc::UnboundedReceiver<NetEvent>) {
        while let Some(event) = events.recv().await {
            match event {
                NetEvent::Delivery(env) => {
                    if let Err(e) = self.handle_delivery(*env).await {
                        self.emit(Event::Error(format!("incoming message: {e:#}")));
                    }
                }
                NetEvent::Goodbye(reason) => {
                    self.emit(Event::Status(format!(
                        "server closed the connection ({reason:?})"
                    )));
                }
                NetEvent::Closed => {
                    *self.inner.conn.lock().await = None;
                    self.emit(Event::Disconnected);
                    return;
                }
            }
        }
    }

    // ---- conversations ----------------------------------------------------------------

    pub async fn refresh_conversations(&self) -> anyhow::Result<()> {
        let conn = self.conn().await?;
        let server_frame::Body::Conversations(list) = conn
            .request(client_frame::Body::ListConversations(
                wire::ListConversations {},
            ))
            .await?
        else {
            bail!("unexpected conversation list reply");
        };
        let me = self
            .store()
            .state
            .account
            .as_ref()
            .expect("account exists")
            .user_id
            .clone();
        let mut store = self.store();
        for c in list.conversations {
            let Some((id, name)) = c
                .member_user_ids
                .iter()
                .zip(&c.member_usernames)
                .find(|(id, _)| **id != me)
                .map(|(i, n)| (i.clone(), n.clone()))
            else {
                continue;
            };
            store.state.peers.entry(id.clone()).or_default().username = name.clone();
            store.state.conversations.insert(
                c.conversation_id.clone(),
                Conv {
                    id: c.conversation_id,
                    peer_user_id: id,
                    peer_username: name,
                },
            );
        }
        store.save()?;
        drop(store);
        self.emit(Event::Conversations);
        Ok(())
    }

    /// Opens (or creates) the direct conversation with `username`.
    pub async fn open_dm(&self, username: &str) -> anyhow::Result<String> {
        let conn = self.conn().await?;
        let reply = conn
            .request(client_frame::Body::OpenDirectConversation(
                wire::OpenDirectConversation {
                    peer_username: username.to_owned(),
                },
            ))
            .await
            .map_err(|e| match e.downcast_ref::<NetError>() {
                Some(NetError::Server {
                    code: proto::common::v1::ErrorCode::NotFound,
                    ..
                }) => {
                    anyhow!("there's no one called @{username}")
                }
                _ => e,
            })?;
        let server_frame::Body::DirectConversation(dc) = reply else {
            bail!("unexpected reply")
        };
        {
            let mut store = self.store();
            store
                .state
                .peers
                .entry(dc.peer_user_id.clone())
                .or_default()
                .username = username.to_owned();
            store.state.conversations.insert(
                dc.conversation_id.clone(),
                Conv {
                    id: dc.conversation_id.clone(),
                    peer_user_id: dc.peer_user_id,
                    peer_username: username.to_owned(),
                },
            );
            store.save()?;
        }
        self.emit(Event::Conversations);
        Ok(dc.conversation_id)
    }

    // ---- sending ----------------------------------------------------------------------------

    pub async fn send_text(&self, conv_id: &str, text: &str) -> anyhow::Result<()> {
        let conn = self.conn().await?;
        let conv = self
            .store()
            .state
            .conversations
            .get(conv_id)
            .cloned()
            .context("unknown conversation")?;
        let (me, client_message_id, ts) = {
            let store = self.store();
            (
                store
                    .state
                    .account
                    .as_ref()
                    .expect("account")
                    .username
                    .clone(),
                Uuid::new_v4().to_string(),
                now_ms(),
            )
        };
        self.push_message(
            conv_id,
            ChatMessage {
                id: client_message_id.clone(),
                client_message_id: client_message_id.clone(),
                from_me: true,
                sender: me,
                text: text.to_owned(),
                ts,
                seq: 0,
                state: Delivery::Sending,
                system: false,
            },
        )?;

        let payload = serde_json::to_vec(&Payload {
            v: 1,
            body: text.to_owned(),
            ts,
        })?;
        match self
            .deliver(&conn, &conv, &client_message_id, &payload)
            .await
        {
            Ok(done) => {
                self.update_message(conv_id, &client_message_id, |m| {
                    m.id = done.message_id.clone();
                    m.seq = done.server_seq;
                    m.state = Delivery::Sent;
                })?;
                Ok(())
            }
            Err(e) => {
                self.update_message(conv_id, &client_message_id, |m| m.state = Delivery::Failed)?;
                Err(e)
            }
        }
    }

    async fn deliver(
        &self,
        conn: &Connection,
        conv: &Conv,
        client_message_id: &str,
        payload: &[u8],
    ) -> anyhow::Result<wire::SendResult> {
        let mut last_err = anyhow!("could not send");
        for _ in 0..3 {
            let devices = self.ensure_sessions(conn, &conv.peer_user_id).await?;
            let Some(envelopes) = self.encrypt_for(&conv.peer_user_id, &devices, payload)? else {
                continue; // a session could not send yet and was dropped; start over
            };
            let reply = conn
                .request(client_frame::Body::SendMessage(wire::SendMessage {
                    conversation_id: conv.id.clone(),
                    client_message_id: client_message_id.to_owned(),
                    envelopes,
                }))
                .await;
            match reply {
                Ok(server_frame::Body::SendResult(r)) => return Ok(r),
                Ok(_) => bail!("unexpected send reply"),
                Err(e) => {
                    let stale = matches!(
                        e.downcast_ref::<NetError>(),
                        Some(NetError::Server {
                            code: proto::common::v1::ErrorCode::PermissionDenied,
                            ..
                        })
                    );
                    if !stale {
                        return Err(e);
                    }
                    // The peer's devices changed: forget what we knew and retry.
                    let mut store = self.store();
                    if let Some(peer) = store.state.peers.get_mut(&conv.peer_user_id) {
                        peer.devices.clear();
                    }
                    store
                        .state
                        .sessions
                        .retain(|k, _| !k.starts_with(&format!("{}:", conv.peer_user_id)));
                    last_err = e;
                }
            }
        }
        Err(last_err)
    }

    /// Makes sure we hold a session with every device of the peer. Returns the device ids.
    async fn ensure_sessions(
        &self,
        conn: &Connection,
        peer_user_id: &str,
    ) -> anyhow::Result<Vec<String>> {
        {
            let store = self.store();
            if let Some(peer) = store.state.peers.get(peer_user_id) {
                let complete = !peer.devices.is_empty()
                    && peer.devices.iter().all(|d| {
                        store
                            .state
                            .sessions
                            .contains_key(&format!("{peer_user_id}:{d}"))
                    });
                if complete {
                    return Ok(peer.devices.clone());
                }
            }
        }
        let reply = conn
            .request(client_frame::Body::FetchPrekeyBundles(
                wire::FetchPrekeyBundles {
                    user_id: peer_user_id.to_owned(),
                },
            ))
            .await?;
        let server_frame::Body::PrekeyBundles(bundles) = reply else {
            bail!("unexpected bundle reply")
        };
        if bundles.bundles.is_empty() {
            let name = self
                .store()
                .state
                .peers
                .get(peer_user_id)
                .map(|p| p.username.clone())
                .unwrap_or_default();
            bail!("{name} can't receive messages yet: they haven't opened Peerku since signing up");
        }

        let mut changed = false;
        let mut store = self.store();
        let identity = store
            .state
            .account
            .as_ref()
            .expect("account")
            .identity
            .clone();
        let mut devices = Vec::new();
        for b in bundles.bundles {
            let key = format!("{peer_user_id}:{}", b.device_id);
            devices.push(b.device_id.clone());
            let identity_key = array32(&b.identity_key, "identity key")?;
            changed |= note_identity(&mut store.state, peer_user_id, &b.device_id, identity_key);
            if store.state.sessions.contains_key(&key) {
                continue;
            }
            let signed = b.signed_prekey.context("bundle without a signed prekey")?;
            let bundle = PreKeyBundle {
                identity_key,
                signed_prekey_id: signed.key_id,
                signed_prekey: array32(&signed.public_key, "signed prekey")?,
                signed_prekey_signature: signed.signature,
                one_time_prekey: match b.one_time_prekey {
                    Some(k) => Some((k.key_id, array32(&k.public_key, "one-time prekey")?)),
                    None => None,
                },
            };
            let session = Session::initiate(&identity, &bundle)
                .map_err(|e| anyhow!("{e}: refusing to talk to this device"))?;
            store.state.sessions.insert(key, session);
        }
        store
            .state
            .peers
            .entry(peer_user_id.to_owned())
            .or_default()
            .devices = devices.clone();
        store.save()?;
        drop(store);
        if changed {
            self.warn_key_changed(peer_user_id)?;
        }
        Ok(devices)
    }

    /// One ciphertext per peer device. `None` means a session was unusable and dropped.
    fn encrypt_for(
        &self,
        peer_user_id: &str,
        devices: &[String],
        payload: &[u8],
    ) -> anyhow::Result<Option<Vec<DeviceEnvelope>>> {
        let mut store = self.store();
        let mut out = Vec::new();
        for device in devices {
            let key = format!("{peer_user_id}:{device}");
            let session = store
                .state
                .sessions
                .get_mut(&key)
                .context("missing session")?;
            let (is_prekey, ciphertext) = match session.encrypt(payload) {
                Ok(v) => v,
                Err(e2ee::Error::NotReady) => {
                    store.state.sessions.remove(&key);
                    store.save()?;
                    return Ok(None);
                }
                Err(e) => return Err(anyhow!("encryption failed: {e}")),
            };
            out.push(DeviceEnvelope {
                recipient_user_id: peer_user_id.to_owned(),
                recipient_device_id: device.clone(),
                r#type: if is_prekey {
                    EnvelopeType::PrekeyMessage
                } else {
                    EnvelopeType::Message
                } as i32,
                ciphertext,
                sealed_sender: Vec::new(),
            });
        }
        store.save()?; // the ratchet moved: persist before the network can fail
        Ok(Some(out))
    }

    // ---- receiving ----------------------------------------------------------------------------

    async fn handle_delivery(&self, env: proto::common::v1::Envelope) -> anyhow::Result<()> {
        let conn = self.conn().await?;
        if self.store().state.seen.contains(&env.message_id) {
            self.ack(&conn, &env.message_id).await;
            return Ok(());
        }

        let decrypted = self.decrypt(&env);
        let (text, ts) = match decrypted {
            Ok((plain, key_changed)) => {
                if key_changed {
                    if !self
                        .store()
                        .state
                        .conversations
                        .contains_key(&env.conversation_id)
                    {
                        let _ = self.refresh_conversations().await;
                    }
                    self.warn_key_changed(&env.sender_user_id)?;
                }
                let p: Payload =
                    serde_json::from_slice(&plain).context("unreadable message body")?;
                (sanitize(&p.body), p.ts)
            }
            Err(e) => {
                // Acknowledge anyway: redelivering a message we cannot read helps nobody.
                self.store().mark_seen(&env.message_id);
                self.store().save()?;
                self.ack(&conn, &env.message_id).await;
                bail!("could not decrypt a message ({e:#}); it was dropped");
            }
        };

        if !self
            .store()
            .state
            .conversations
            .contains_key(&env.conversation_id)
        {
            let _ = self.refresh_conversations().await;
        }
        let sender = self
            .store()
            .state
            .conversations
            .get(&env.conversation_id)
            .map_or_else(
                || env.sender_user_id.chars().take(8).collect(),
                |c| sanitize(&c.peer_username),
            );

        self.push_message(
            &env.conversation_id,
            ChatMessage {
                id: env.message_id.clone(),
                client_message_id: env.client_message_id.clone(),
                from_me: false,
                sender,
                text,
                ts,
                seq: env.server_seq,
                state: Delivery::Received,
                system: false,
            },
        )?;
        {
            let mut store = self.store();
            store.mark_seen(&env.message_id);
            store.save()?; // stored on disk before we tell the server it can forget it
        }
        self.ack(&conn, &env.message_id).await;
        Ok(())
    }

    /// Returns the plaintext, and whether the sender's identity key was new to us.
    fn decrypt(&self, env: &proto::common::v1::Envelope) -> anyhow::Result<(Vec<u8>, bool)> {
        let key = format!("{}:{}", env.sender_user_id, env.sender_device_id);
        let kind = EnvelopeType::try_from(env.r#type).unwrap_or(EnvelopeType::Unspecified);
        let incoming = Incoming::parse(kind == EnvelopeType::PrekeyMessage, &env.ciphertext)
            .map_err(|e| anyhow!("{e}"))?;
        let mut store = self.store();

        if let Some(header) = &incoming.header {
            let existing_matches = store
                .state
                .sessions
                .get(&key)
                .is_some_and(|s| s.x3dh_ephemeral() == header.ephemeral_key);
            if !existing_matches {
                // A new session from this device. Only commit it if the message decrypts.
                let account = store.state.account.as_ref().expect("account");
                let signed_prekey = if account.signed_prekey.id == header.signed_prekey_id {
                    &account.signed_prekey
                } else {
                    account
                        .retired_signed_prekeys
                        .iter()
                        .map(|(_, k)| k)
                        .find(|k| k.id == header.signed_prekey_id)
                        .context("message addressed to an unknown signed prekey")?
                };
                let otpk = match header.one_time_prekey_id {
                    Some(id) => Some(
                        account
                            .one_time
                            .get(&id)
                            .cloned()
                            .context("one-time prekey already used")?,
                    ),
                    None => None,
                };
                let mut session =
                    Session::accept(&account.identity, signed_prekey, otpk.as_ref(), header)
                        .map_err(|e| anyhow!("{e}"))?;
                let plain = session
                    .decrypt(&incoming.ratchet)
                    .map_err(|e| anyhow!("{e}"))?;
                if let Some(id) = header.one_time_prekey_id {
                    store
                        .state
                        .account
                        .as_mut()
                        .expect("account")
                        .one_time
                        .remove(&id);
                }
                store.state.sessions.insert(key, session);
                let changed = note_identity(
                    &mut store.state,
                    &env.sender_user_id,
                    &env.sender_device_id,
                    header.identity_key,
                );
                return Ok((plain, changed));
            }
        }
        let session = store
            .state
            .sessions
            .get_mut(&key)
            .context("no session with this sender")?;
        Ok((
            session
                .decrypt(&incoming.ratchet)
                .map_err(|e| anyhow!("{e}"))?,
            false,
        ))
    }

    async fn ack(&self, conn: &Connection, message_id: &str) {
        let ack = client_frame::Body::Ack(wire::AckMessages {
            message_ids: vec![message_id.to_owned()],
        });
        if let Err(e) = conn.request(ack).await {
            self.emit(Event::Error(format!("ack failed: {e:#}")));
        }
    }

    // ---- history helpers -------------------------------------------------------------------------

    fn push_message(&self, conv_id: &str, msg: ChatMessage) -> anyhow::Result<()> {
        let msg_id = msg.id.clone();
        {
            let mut store = self.store();
            store
                .state
                .messages
                .entry(conv_id.to_owned())
                .or_default()
                .push(msg);
            store.save()?;
        }
        self.emit(Event::Message {
            conv_id: conv_id.to_owned(),
            msg_id,
        });
        Ok(())
    }

    fn update_message(
        &self,
        conv_id: &str,
        client_message_id: &str,
        f: impl FnOnce(&mut ChatMessage),
    ) -> anyhow::Result<()> {
        let msg_id = {
            let mut store = self.store();
            let msgs = store.state.messages.entry(conv_id.to_owned()).or_default();
            let Some(m) = msgs
                .iter_mut()
                .find(|m| m.client_message_id == client_message_id && m.from_me)
            else {
                return Ok(());
            };
            f(m);
            let id = m.id.clone();
            store.save()?;
            id
        };
        self.emit(Event::Message {
            conv_id: conv_id.to_owned(),
            msg_id,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Client, Config, sanitize};
    use crate::store::Account;
    use e2ee::{IdentityKeyPair, SignedPreKey};

    fn client_with_account(dir: &std::path::Path, made_at: i64) -> Client {
        let (client, _events) = Client::open(
            dir,
            Config {
                server: String::new(),
                ca: dir.join("ca"),
            },
        )
        .unwrap();
        let identity = IdentityKeyPair::generate();
        let signed_prekey = SignedPreKey::generate(&identity, 1);
        client.store().state.account = Some(Account {
            username: "alice".into(),
            user_id: String::new(),
            device_id: String::new(),
            registration_id: 1,
            identity,
            signed_prekey,
            signed_prekey_at: made_at,
            retired_signed_prekeys: Vec::new(),
            one_time: Default::default(),
            next_one_time_id: 1,
            prekeys_uploaded: true,
        });
        client
    }

    #[test]
    fn signed_prekeys_rotate_weekly_and_retire_after_30_days() {
        let dir = std::env::temp_dir().join(format!("peerku-test-{}", uuid::Uuid::new_v4()));
        let fresh = client_with_account(&dir, super::now_ms());
        fresh.rotate_signed_prekey().unwrap();
        assert_eq!(
            fresh
                .store()
                .state
                .account
                .as_ref()
                .unwrap()
                .signed_prekey
                .id,
            1,
            "a new key stays"
        );

        let old = client_with_account(&dir, super::now_ms() - 8 * 24 * 3600 * 1000);
        old.rotate_signed_prekey().unwrap();
        {
            let store = old.store();
            let a = store.state.account.as_ref().unwrap();
            assert_eq!(a.signed_prekey.id, 2);
            assert_eq!(a.retired_signed_prekeys.len(), 1);
            assert_eq!(a.retired_signed_prekeys[0].1.id, 1);
        }
        // a retired key older than 30 days is dropped on the next pass
        old.store()
            .state
            .account
            .as_mut()
            .unwrap()
            .retired_signed_prekeys[0]
            .0 -= 31 * 24 * 3600 * 1000;
        old.rotate_signed_prekey().unwrap();
        assert!(
            old.store()
                .state
                .account
                .as_ref()
                .unwrap()
                .retired_signed_prekeys
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn strips_terminal_escapes_and_bidi_overrides() {
        assert_eq!(
            sanitize("hi\u{1b}[2J\u{1b}]0;pwned\u{7}"),
            "hi\u{FFFD}[2J\u{FFFD}]0;pwned\u{FFFD}"
        );
        assert_eq!(sanitize("a\u{9b}31mb"), "a\u{FFFD}31mb");
        assert_eq!(sanitize("evil\u{202E}gnp.exe"), "evil\u{FFFD}gnp.exe");
        assert_eq!(sanitize("two\nlines\tand tab"), "two\nlines and tab");
        assert_eq!(sanitize("plain ünïcode ✓"), "plain ünïcode ✓");
    }
}
