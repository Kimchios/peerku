//! Byte layout of the opaque `ciphertext` field.
//!
//! * `MESSAGE`:         the ratchet message (`dh(32) || pn(4) || n(4) || aead`)
//! * `PREKEY_MESSAGE`:  `version(1) || identity(32) || ephemeral(32) || spk_id(4)
//!                       || has_otpk(1) || [otpk_id(4)] || ratchet message`
//!
//! Integers are big-endian.

use crate::Error;

const VERSION: u8 = 1;

/// The X3DH header carried by a session's first messages.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct X3dhHeader {
    pub identity_key: [u8; 32],
    pub ephemeral_key: [u8; 32],
    pub signed_prekey_id: u32,
    pub one_time_prekey_id: Option<u32>,
}

/// A parsed envelope ciphertext.
pub struct Incoming {
    pub header: Option<X3dhHeader>,
    pub ratchet: Vec<u8>,
}

pub fn wrap_prekey_message(header: &X3dhHeader, ratchet: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(72 + ratchet.len());
    out.push(VERSION);
    out.extend_from_slice(&header.identity_key);
    out.extend_from_slice(&header.ephemeral_key);
    out.extend_from_slice(&header.signed_prekey_id.to_be_bytes());
    match header.one_time_prekey_id {
        Some(id) => {
            out.push(1);
            out.extend_from_slice(&id.to_be_bytes());
        }
        None => out.push(0),
    }
    out.extend_from_slice(ratchet);
    out
}

impl Incoming {
    /// `prekey` is true for `PREKEY_MESSAGE` envelopes.
    pub fn parse(prekey: bool, bytes: &[u8]) -> Result<Self, Error> {
        if !prekey {
            return Ok(Self {
                header: None,
                ratchet: bytes.to_vec(),
            });
        }
        let mut r = Reader(bytes);
        if r.take(1)?[0] != VERSION {
            return Err(Error::Malformed);
        }
        let identity_key = r.array()?;
        let ephemeral_key = r.array()?;
        let signed_prekey_id = u32::from_be_bytes(r.array()?);
        let one_time_prekey_id = match r.take(1)?[0] {
            0 => None,
            1 => Some(u32::from_be_bytes(r.array()?)),
            _ => return Err(Error::Malformed),
        };
        Ok(Self {
            header: Some(X3dhHeader {
                identity_key,
                ephemeral_key,
                signed_prekey_id,
                one_time_prekey_id,
            }),
            ratchet: r.0.to_vec(),
        })
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if self.0.len() < n {
            return Err(Error::Malformed);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Malformed)
    }
}
