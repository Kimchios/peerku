//! On-disk profile: identity keys, ratchet sessions, conversations and history.
//!
//! The server keeps nothing after delivery, so this file is the only copy of
//! your history. It holds private keys: it is written with mode 0600 but is
//! not encrypted at rest.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use anyhow::Context;
use e2ee::{IdentityKeyPair, OneTimePreKey, Session, SignedPreKey};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Account {
    pub username: String,
    pub user_id: String,
    pub device_id: String,
    pub registration_id: u32,
    pub identity: IdentityKeyPair,
    pub signed_prekey: SignedPreKey,
    /// When the current signed prekey was made, Unix milliseconds (0 means unknown: rotate now).
    #[serde(default)]
    pub signed_prekey_at: i64,
    /// Retired signed prekeys with the time they were retired, kept 30 days so first messages
    /// that were addressed to them still decrypt.
    #[serde(default)]
    pub retired_signed_prekeys: Vec<(i64, SignedPreKey)>,
    pub one_time: BTreeMap<u32, OneTimePreKey>,
    pub next_one_time_id: u32,
    pub prekeys_uploaded: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Conv {
    pub id: String,
    pub peer_user_id: String,
    pub peer_username: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Peer {
    pub username: String,
    pub devices: Vec<String>,
    /// Identity key per device, as first seen (trust on first use).
    #[serde(default)]
    pub identity_keys: BTreeMap<String, [u8; 32]>,
    /// Set by /verified; cleared when a key changes.
    #[serde(default)]
    pub verified: Option<Verified>,
    /// A key changed after the contact was verified.
    #[serde(default)]
    pub key_changed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Verified {
    pub number: String,
    /// Unix milliseconds.
    pub at: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    Sending,
    Sent,
    Failed,
    Received,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Server message id once known, else the client message id.
    pub id: String,
    pub client_message_id: String,
    pub from_me: bool,
    pub sender: String,
    pub text: String,
    /// Unix milliseconds.
    pub ts: i64,
    pub seq: u64,
    pub state: Delivery,
    /// A line from Peerku itself in the conversation (a changed safety number), not a message.
    #[serde(default)]
    pub system: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub account: Option<Account>,
    /// "<user_id>:<device_id>" to ratchet session.
    pub sessions: HashMap<String, Session>,
    pub peers: HashMap<String, Peer>,
    pub conversations: HashMap<String, Conv>,
    pub messages: HashMap<String, Vec<ChatMessage>>,
    /// Recently processed server message ids, to drop redeliveries.
    pub seen: VecDeque<String>,
}

pub struct Store {
    path: PathBuf,
    pub state: State,
}

impl Store {
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        let path = dir.join("state.json");
        let state = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("state.json is corrupt")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { path, state })
    }

    /// Atomic write: a crash never leaves a half-written state file.
    pub fn save(&self) -> anyhow::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&serde_json::to_vec(&self.state)?)?;
        file.sync_all()?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Deletes the profile's state for good, after the account was deleted on the server.
    pub fn destroy(&mut self) -> anyhow::Result<()> {
        self.state = State::default();
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub fn mark_seen(&mut self, id: &str) {
        self.state.seen.push_back(id.to_owned());
        while self.state.seen.len() > 5000 {
            self.state.seen.pop_front();
        }
    }
}
