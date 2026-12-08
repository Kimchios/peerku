# e2ee

X3DH key agreement and the Double Ratchet for Peerku clients. **Not audited**: read [ADR 0013](../../docs/adr/0013-client-e2ee-implementation.md) before trusting it.

- `IdentityKeyPair`: Ed25519 identity, with its X25519 form for DH.
- `SignedPreKey`, `OneTimePreKey`, `PreKeyBundle`: key material and what the server hands out.
- `Session::initiate` / `Session::accept`: X3DH as initiator or responder.
- `Session::encrypt` / `Session::decrypt`: Double Ratchet with skipped-message keys; failed decryption never corrupts the session.
- `Incoming::parse` and `wrap_prekey_message`: the byte layout of the envelope `ciphertext`.
- `safety_number`: the 60 digits two people compare (ADR 0015).

Sessions are `serde`-serialisable so clients can persist them.
