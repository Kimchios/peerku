use crate::*;

struct Bob {
    identity: IdentityKeyPair,
    spk: SignedPreKey,
    otpk: OneTimePreKey,
}

impl Bob {
    fn new() -> Self {
        let identity = IdentityKeyPair::generate();
        let spk = SignedPreKey::generate(&identity, 7);
        Self {
            identity,
            spk,
            otpk: OneTimePreKey::generate(42),
        }
    }

    fn bundle(&self, with_otpk: bool) -> PreKeyBundle {
        PreKeyBundle {
            identity_key: self.identity.public(),
            signed_prekey_id: self.spk.id,
            signed_prekey: self.spk.public,
            signed_prekey_signature: self.spk.signature.clone(),
            one_time_prekey: with_otpk.then_some((self.otpk.id, self.otpk.public)),
        }
    }

    fn accept(&self, incoming: &Incoming, use_otpk: bool) -> Session {
        let header = incoming.header.as_ref().expect("prekey message");
        Session::accept(
            &self.identity,
            &self.spk,
            use_otpk.then_some(&self.otpk),
            header,
        )
        .unwrap()
    }
}

fn handshake(with_otpk: bool) -> (Session, Session, Bob, Vec<u8>) {
    let alice = IdentityKeyPair::generate();
    let bob = Bob::new();
    let mut a = Session::initiate(&alice, &bob.bundle(with_otpk)).unwrap();
    let (prekey, first) = a.encrypt(b"hello bob").unwrap();
    assert!(prekey);
    let incoming = Incoming::parse(true, &first).unwrap();
    let mut b = bob.accept(&incoming, with_otpk);
    assert_eq!(b.decrypt(&incoming.ratchet).unwrap(), b"hello bob");
    (a, b, bob, first)
}

#[test]
fn first_message_and_reply() {
    for otpk in [true, false] {
        let (mut a, mut b, ..) = handshake(otpk);
        let (kind, reply) = b.encrypt(b"hi alice").unwrap();
        assert!(!kind);
        assert_eq!(a.decrypt(&reply).unwrap(), b"hi alice");
        assert!(!a.is_unacknowledged());
        let (kind, next) = a.encrypt(b"second").unwrap();
        assert!(!kind, "header is dropped once the peer has answered");
        assert_eq!(b.decrypt(&next).unwrap(), b"second");
    }
}

#[test]
fn long_back_and_forth_with_ratchet_turns() {
    let (mut a, mut b, ..) = handshake(true);
    let (_, ack) = b.encrypt(b"ack").unwrap();
    a.decrypt(&ack).unwrap();
    for i in 0..50 {
        let text = format!("a{i}");
        let (prekey, m) = a.encrypt(text.as_bytes()).unwrap();
        assert!(!prekey);
        assert_eq!(b.decrypt(&m).unwrap(), text.as_bytes());
        let text = format!("b{i}");
        let (_, m) = b.encrypt(text.as_bytes()).unwrap();
        assert_eq!(a.decrypt(&m).unwrap(), text.as_bytes());
    }
}

#[test]
fn out_of_order_and_skipped_messages() {
    let (mut a, mut b, ..) = handshake(true);
    let (_, reply) = b.encrypt(b"ack").unwrap();
    a.decrypt(&reply).unwrap();

    let msgs: Vec<_> = (0..5)
        .map(|i| a.encrypt(format!("m{i}").as_bytes()).unwrap().1)
        .collect();
    // Deliver 3, 1, 4, 0, 2
    for i in [3usize, 1, 4, 0, 2] {
        assert_eq!(b.decrypt(&msgs[i]).unwrap(), format!("m{i}").as_bytes());
    }
}

#[test]
fn replay_and_tamper_are_rejected_and_do_not_corrupt_state() {
    let (mut a, mut b, ..) = handshake(true);
    let (_, reply) = b.encrypt(b"ack").unwrap();
    a.decrypt(&reply).unwrap();

    let (_, m) = a.encrypt(b"secret").unwrap();
    let mut tampered = m.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(b.decrypt(&tampered).is_err());
    // The genuine message still works afterwards.
    assert_eq!(b.decrypt(&m).unwrap(), b"secret");
    // Replaying it fails.
    assert!(b.decrypt(&m).is_err());
}

#[test]
fn bad_signed_prekey_signature_is_rejected() {
    let alice = IdentityKeyPair::generate();
    let bob = Bob::new();
    let mut bundle = bob.bundle(true);
    bundle.signed_prekey_signature[0] ^= 1;
    assert!(matches!(
        Session::initiate(&alice, &bundle),
        Err(Error::BadSignature)
    ));

    let mut bundle = bob.bundle(true);
    bundle.signed_prekey = [9u8; 32]; // swapped key, original signature
    assert!(matches!(
        Session::initiate(&alice, &bundle),
        Err(Error::BadSignature)
    ));
}

#[test]
fn responder_cannot_send_before_receiving() {
    let alice = IdentityKeyPair::generate();
    let bob = Bob::new();
    let a = Session::initiate(&alice, &bob.bundle(true)).unwrap();
    let header = a.pending_header().unwrap().clone();
    let mut b = Session::accept(&bob.identity, &bob.spk, Some(&bob.otpk), &header).unwrap();
    assert!(matches!(b.encrypt(b"x"), Err(Error::NotReady)));
}

#[test]
fn sessions_survive_serialization() {
    let (mut a, mut b, ..) = handshake(true);
    let (_, reply) = b.encrypt(b"ack").unwrap();
    a.decrypt(&reply).unwrap();

    let a2: Session = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
    let mut a = a2;
    let (_, m) = a.encrypt(b"after reload").unwrap();
    assert_eq!(b.decrypt(&m).unwrap(), b"after reload");
}

#[test]
fn identity_ed25519_and_x25519_forms_agree() {
    // Two parties derive the same secret from the Ed25519 to X25519 conversion.
    let a = IdentityKeyPair::generate();
    let b = IdentityKeyPair::generate();
    let ab = crate::keys::dh(
        &a.dh_secret(),
        &crate::keys::ed_to_x25519(&b.public()).unwrap(),
    )
    .unwrap();
    let ba = crate::keys::dh(
        &b.dh_secret(),
        &crate::keys::ed_to_x25519(&a.public()).unwrap(),
    )
    .unwrap();
    assert_eq!(ab, ba);
}
