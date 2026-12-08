//! X3DH session setup and the Double Ratchet.

use chacha20poly1305::{
    ChaCha20Poly1305, Key, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::{
    Error, IdentityKeyPair, OneTimePreKey, PreKeyBundle, SignedPreKey,
    keys::{dh, ed_to_x25519, new_dh_pair},
    wire::{X3dhHeader, wrap_prekey_message},
};

const MAX_SKIP: u32 = 1000;
const MAX_STORED_SKIPPED: usize = 2000;
const HEADER_LEN: usize = 40;

#[derive(Clone, Serialize, Deserialize)]
struct State {
    rk: [u8; 32],
    dhs_secret: [u8; 32],
    dhs_public: [u8; 32],
    dhr: Option<[u8; 32]>,
    cks: Option<[u8; 32]>,
    ckr: Option<[u8; 32]>,
    ns: u32,
    nr: u32,
    pn: u32,
    /// (peer ratchet public key, message number, message key)
    skipped: Vec<([u8; 32], u32, [u8; 32])>,
}

/// One end of a Double Ratchet session with one peer device.
#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    state: State,
    /// Associated data bound into every message: initiator identity || responder identity.
    ad: Vec<u8>,
    peer_identity: [u8; 32],
    /// The initiator keeps sending the X3DH header until the peer answers.
    pending_header: Option<X3dhHeader>,
    /// Ephemeral key of the X3DH run that created this session.
    x3dh_ephemeral: [u8; 32],
}

fn x3dh_kdf(parts: &[[u8; 32]]) -> [u8; 32] {
    let mut ikm = vec![0xFFu8; 32];
    for p in parts {
        ikm.extend_from_slice(p);
    }
    let hk = Hkdf::<Sha256>::new(Some(&[0u8; 32]), &ikm);
    let mut sk = [0u8; 32];
    hk.expand(b"peerku-x3dh-v1", &mut sk)
        .expect("32 bytes is a valid HKDF length");
    sk
}

fn kdf_rk(rk: &[u8; 32], dh_out: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let hk = Hkdf::<Sha256>::new(Some(rk), dh_out);
    let mut out = [0u8; 64];
    hk.expand(b"peerku-ratchet-v1", &mut out)
        .expect("64 bytes is a valid HKDF length");
    let (mut new_rk, mut ck) = ([0u8; 32], [0u8; 32]);
    new_rk.copy_from_slice(&out[..32]);
    ck.copy_from_slice(&out[32..]);
    (new_rk, ck)
}

fn kdf_ck(ck: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let step = |byte: u8| -> [u8; 32] {
        let mut mac =
            <Hmac<Sha256> as Mac>::new_from_slice(ck).expect("HMAC accepts any key length");
        mac.update(&[byte]);
        mac.finalize().into_bytes().into()
    };
    (step(2), step(1))
}

fn seal(mk: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, Error> {
    let (key, nonce) = message_cipher_params(mk);
    ChaCha20Poly1305::new(&Key::from(key))
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| Error::Decrypt)
}

fn open(mk: &[u8; 32], aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, Error> {
    let (key, nonce) = message_cipher_params(mk);
    ChaCha20Poly1305::new(&Key::from(key))
        .decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| Error::Decrypt)
}

fn message_cipher_params(mk: &[u8; 32]) -> ([u8; 32], [u8; 12]) {
    let hk = Hkdf::<Sha256>::new(None, mk);
    let mut okm = [0u8; 44];
    hk.expand(b"peerku-msg-v1", &mut okm)
        .expect("44 bytes is a valid HKDF length");
    let (mut key, mut nonce) = ([0u8; 32], [0u8; 12]);
    key.copy_from_slice(&okm[..32]);
    nonce.copy_from_slice(&okm[32..]);
    (key, nonce)
}

fn header_bytes(dh_public: &[u8; 32], pn: u32, n: u32) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..32].copy_from_slice(dh_public);
    h[32..36].copy_from_slice(&pn.to_be_bytes());
    h[36..].copy_from_slice(&n.to_be_bytes());
    h
}

impl State {
    fn skip_message_keys(&mut self, until: u32) -> Result<(), Error> {
        let Some(mut ckr) = self.ckr else {
            return Ok(());
        };
        if until.saturating_sub(self.nr) > MAX_SKIP {
            return Err(Error::TooManySkipped);
        }
        let dhr = self
            .dhr
            .expect("a receiving chain implies a remote ratchet key");
        while self.nr < until {
            let (next, mk) = kdf_ck(&ckr);
            ckr = next;
            self.skipped.push((dhr, self.nr, mk));
            self.nr += 1;
        }
        self.ckr = Some(ckr);
        if self.skipped.len() > MAX_STORED_SKIPPED {
            let excess = self.skipped.len() - MAX_STORED_SKIPPED;
            self.skipped.drain(..excess);
        }
        Ok(())
    }

    fn dh_ratchet(&mut self, remote: [u8; 32]) -> Result<(), Error> {
        self.pn = self.ns;
        self.ns = 0;
        self.nr = 0;
        self.dhr = Some(remote);
        let (rk, ckr) = kdf_rk(&self.rk, &dh(&self.dhs_secret, &remote)?);
        self.rk = rk;
        self.ckr = Some(ckr);
        let (secret, public) = new_dh_pair();
        self.dhs_secret = secret;
        self.dhs_public = public;
        let (rk, cks) = kdf_rk(&self.rk, &dh(&self.dhs_secret, &remote)?);
        self.rk = rk;
        self.cks = Some(cks);
        Ok(())
    }
}

impl Session {
    /// Starts a session with a peer device from its prekey bundle (X3DH initiator).
    pub fn initiate(ours: &IdentityKeyPair, bundle: &PreKeyBundle) -> Result<Self, Error> {
        bundle.verify()?;
        let (ek_secret, ek_public) = new_dh_pair();
        let peer_ik_dh = ed_to_x25519(&bundle.identity_key)?;

        let mut parts = vec![
            dh(&ours.dh_secret(), &bundle.signed_prekey)?,
            dh(&ek_secret, &peer_ik_dh)?,
            dh(&ek_secret, &bundle.signed_prekey)?,
        ];
        if let Some((_, otpk)) = &bundle.one_time_prekey {
            parts.push(dh(&ek_secret, otpk)?);
        }
        let sk = x3dh_kdf(&parts);

        let (dhs_secret, dhs_public) = new_dh_pair();
        let (rk, cks) = kdf_rk(&sk, &dh(&dhs_secret, &bundle.signed_prekey)?);
        Ok(Self {
            state: State {
                rk,
                dhs_secret,
                dhs_public,
                dhr: Some(bundle.signed_prekey),
                cks: Some(cks),
                ckr: None,
                ns: 0,
                nr: 0,
                pn: 0,
                skipped: Vec::new(),
            },
            ad: [ours.public(), bundle.identity_key].concat(),
            peer_identity: bundle.identity_key,
            pending_header: Some(X3dhHeader {
                identity_key: ours.public(),
                ephemeral_key: ek_public,
                signed_prekey_id: bundle.signed_prekey_id,
                one_time_prekey_id: bundle.one_time_prekey.map(|(id, _)| id),
            }),
            x3dh_ephemeral: ek_public,
        })
    }

    /// Accepts a session started by a peer (X3DH responder).
    pub fn accept(
        ours: &IdentityKeyPair,
        signed_prekey: &SignedPreKey,
        one_time_prekey: Option<&OneTimePreKey>,
        header: &X3dhHeader,
    ) -> Result<Self, Error> {
        let peer_ik_dh = ed_to_x25519(&header.identity_key)?;
        let mut parts = vec![
            dh(&signed_prekey.secret, &peer_ik_dh)?,
            dh(&ours.dh_secret(), &header.ephemeral_key)?,
            dh(&signed_prekey.secret, &header.ephemeral_key)?,
        ];
        if let Some(otpk) = one_time_prekey {
            parts.push(dh(&otpk.secret, &header.ephemeral_key)?);
        }
        let sk = x3dh_kdf(&parts);
        Ok(Self {
            state: State {
                rk: sk,
                dhs_secret: signed_prekey.secret,
                dhs_public: signed_prekey.public,
                dhr: None,
                cks: None,
                ckr: None,
                ns: 0,
                nr: 0,
                pn: 0,
                skipped: Vec::new(),
            },
            ad: [header.identity_key, ours.public()].concat(),
            peer_identity: header.identity_key,
            pending_header: None,
            x3dh_ephemeral: header.ephemeral_key,
        })
    }

    /// The X3DH header still attached to outgoing messages, if the peer has not answered yet.
    pub fn pending_header(&self) -> Option<&X3dhHeader> {
        self.pending_header.as_ref()
    }

    pub fn peer_identity(&self) -> [u8; 32] {
        self.peer_identity
    }

    /// Ephemeral key of the X3DH run behind this session; lets the receiver
    /// tell a repeated prekey message from a brand new session.
    pub fn x3dh_ephemeral(&self) -> [u8; 32] {
        self.x3dh_ephemeral
    }

    /// True while every outgoing message still carries the X3DH header.
    pub fn is_unacknowledged(&self) -> bool {
        self.pending_header.is_some()
    }

    /// Encrypts one message. Returns `(is_prekey_message, ciphertext_bytes)`.
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<(bool, Vec<u8>), Error> {
        let cks = self.state.cks.ok_or(Error::NotReady)?;
        let (next, mk) = kdf_ck(&cks);
        self.state.cks = Some(next);

        let header = header_bytes(&self.state.dhs_public, self.state.pn, self.state.ns);
        self.state.ns += 1;
        let aad = [self.ad.as_slice(), &header].concat();
        let mut message = header.to_vec();
        message.extend(seal(&mk, &aad, plaintext)?);

        Ok(match &self.pending_header {
            Some(h) => (true, wrap_prekey_message(h, &message)),
            None => (false, message),
        })
    }

    /// Decrypts a ratchet message (the part after any X3DH header). On failure
    /// the session is left exactly as it was.
    pub fn decrypt(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        if message.len() < HEADER_LEN + 16 {
            return Err(Error::Malformed);
        }
        let (header, ciphertext) = message.split_at(HEADER_LEN);
        let mut dh_public = [0u8; 32];
        dh_public.copy_from_slice(&header[..32]);
        let pn = u32::from_be_bytes(header[32..36].try_into().expect("4 bytes"));
        let n = u32::from_be_bytes(header[36..].try_into().expect("4 bytes"));
        let aad = [self.ad.as_slice(), header].concat();

        // A message we skipped earlier?
        if let Some(i) = self
            .state
            .skipped
            .iter()
            .position(|(k, num, _)| *k == dh_public && *num == n)
        {
            let mk = self.state.skipped[i].2;
            let plain = open(&mk, &aad, ciphertext)?;
            self.state.skipped.remove(i);
            self.pending_header = None;
            return Ok(plain);
        }

        let mut st = self.state.clone();
        if st.dhr != Some(dh_public) {
            st.skip_message_keys(pn)?;
            st.dh_ratchet(dh_public)?;
        }
        st.skip_message_keys(n)?;
        let ckr = st.ckr.ok_or(Error::Decrypt)?;
        let (next, mk) = kdf_ck(&ckr);
        let plain = open(&mk, &aad, ciphertext)?;
        st.ckr = Some(next);
        st.nr += 1;

        self.state = st;
        self.pending_header = None;
        Ok(plain)
    }
}
