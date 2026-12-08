//! End-to-end encryption for Peerku clients: X3DH key agreement followed by a
//! Double Ratchet, modelled on the Signal protocol.
//!
//! **Not audited.** This is a compact implementation built from audited
//! primitives (X25519, Ed25519, HKDF-SHA256, ChaCha20-Poly1305). Before
//! relying on it for real secrets, swap it for libsignal. Differences from
//! Signal: identity keys are Ed25519 (the X25519 form is derived with the
//! standard birational map) instead of XEdDSA, and there is no post-quantum
//! prekey. See docs/adr/0013-client-e2ee-implementation.md.

mod keys;
mod ratchet;
mod safety;
mod wire;

pub use keys::{IdentityKeyPair, OneTimePreKey, PreKeyBundle, SignedPreKey};
pub use ratchet::Session;
pub use safety::safety_number;
pub use wire::{Incoming, X3dhHeader, wrap_prekey_message};

/// Errors from key agreement and message processing.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("signed prekey signature is invalid")]
    BadSignature,
    #[error("invalid or low-order public key")]
    WeakKey,
    #[error("message could not be decrypted")]
    Decrypt,
    #[error("too many skipped messages")]
    TooManySkipped,
    #[error("malformed message")]
    Malformed,
    #[error("session cannot send yet: no message received from the peer")]
    NotReady,
}

#[cfg(test)]
mod tests;
