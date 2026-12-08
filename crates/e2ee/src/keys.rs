use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::Error;

const SPK_DOMAIN: &[u8] = b"peerku-spk-v1\0";

/// A device identity: an Ed25519 key that signs, and whose X25519 form does DH.
#[derive(Clone, Serialize, Deserialize)]
pub struct IdentityKeyPair {
    seed: [u8; 32],
}

impl IdentityKeyPair {
    pub fn generate() -> Self {
        Self {
            seed: SigningKey::generate(&mut OsRng).to_bytes(),
        }
    }

    pub fn signing_key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.seed)
    }

    /// Ed25519 public key, 32 bytes. This is what the server stores.
    pub fn public(&self) -> [u8; 32] {
        self.signing_key().verifying_key().to_bytes()
    }

    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.signing_key().sign(message).to_bytes().to_vec()
    }

    /// X25519 secret equivalent to the Ed25519 secret (same clamped scalar).
    pub(crate) fn dh_secret(&self) -> [u8; 32] {
        let hash = Sha512::digest(self.seed);
        let mut k = [0u8; 32];
        k.copy_from_slice(&hash[..32]);
        k[0] &= 248;
        k[31] &= 127;
        k[31] |= 64;
        k
    }
}

/// Converts an Ed25519 public key to its X25519 (Montgomery) form.
pub(crate) fn ed_to_x25519(ed_public: &[u8; 32]) -> Result<[u8; 32], Error> {
    let key = VerifyingKey::from_bytes(ed_public).map_err(|_| Error::WeakKey)?;
    Ok(key.to_montgomery().to_bytes())
}

pub(crate) fn new_dh_pair() -> ([u8; 32], [u8; 32]) {
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = PublicKey::from(&secret);
    (secret.to_bytes(), public.to_bytes())
}

pub(crate) fn dh(secret: &[u8; 32], public: &[u8; 32]) -> Result<[u8; 32], Error> {
    let shared = StaticSecret::from(*secret).diffie_hellman(&PublicKey::from(*public));
    if shared.was_contributory() {
        Ok(shared.to_bytes())
    } else {
        Err(Error::WeakKey)
    }
}

/// Medium-term X25519 key, signed by the identity key.
#[derive(Clone, Serialize, Deserialize)]
pub struct SignedPreKey {
    pub id: u32,
    pub secret: [u8; 32],
    pub public: [u8; 32],
    pub signature: Vec<u8>,
}

impl SignedPreKey {
    pub fn generate(identity: &IdentityKeyPair, id: u32) -> Self {
        let (secret, public) = new_dh_pair();
        let signature = identity.sign(&[SPK_DOMAIN, &public].concat());
        Self {
            id,
            secret,
            public,
            signature,
        }
    }
}

/// Single-use X25519 key.
#[derive(Clone, Serialize, Deserialize)]
pub struct OneTimePreKey {
    pub id: u32,
    pub secret: [u8; 32],
    pub public: [u8; 32],
}

impl OneTimePreKey {
    pub fn generate(id: u32) -> Self {
        let (secret, public) = new_dh_pair();
        Self { id, secret, public }
    }
}

/// What an initiator downloads from the server to start a session with one device.
#[derive(Clone, Debug)]
pub struct PreKeyBundle {
    pub identity_key: [u8; 32],
    pub signed_prekey_id: u32,
    pub signed_prekey: [u8; 32],
    pub signed_prekey_signature: Vec<u8>,
    pub one_time_prekey: Option<(u32, [u8; 32])>,
}

impl PreKeyBundle {
    pub(crate) fn verify(&self) -> Result<(), Error> {
        let key = VerifyingKey::from_bytes(&self.identity_key).map_err(|_| Error::BadSignature)?;
        let sig = Signature::from_slice(&self.signed_prekey_signature)
            .map_err(|_| Error::BadSignature)?;
        key.verify(&[SPK_DOMAIN, &self.signed_prekey].concat(), &sig)
            .map_err(|_| Error::BadSignature)
    }
}
