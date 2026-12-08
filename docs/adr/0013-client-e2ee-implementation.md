# 0013. The client implements X3DH and the Double Ratchet itself

Status: accepted

## Context

ADR 0002 chose the Signal protocol. The reference implementation, libsignal, is a git-only dependency with a heavy native build (BoringSSL, extra codegen), which would make the first build of the client slow and fragile. We wanted a client people can build with `cargo build`.

## Decision

`crates/e2ee` implements X3DH and the Double Ratchet from audited primitives: X25519 and Ed25519 (dalek), HKDF-SHA256 and HMAC-SHA256 (RustCrypto), ChaCha20-Poly1305. It follows the Signal specifications, with these deliberate differences:

- Identity keys are **Ed25519**; the X25519 form used for Diffie-Hellman is derived with the standard birational map. Signal uses XEdDSA to sign with a Curve25519 key.
- Message keys are expanded with HKDF into a ChaCha20-Poly1305 key and nonce, and associated data is `identity_initiator || identity_responder || header`.
- No post-quantum prekey (PQXDH).
- Header encryption and sealed sender are not implemented.

The server is unaffected: it handles opaque bytes and 32-byte public keys either way.

## Consequences

- The crypto has **not been audited**. It has unit tests (handshake, out-of-order delivery, tamper and replay rejection, serialisation) but that is not a substitute for review. Treat it as a working prototype and swap in libsignal, behind the same `Session` interface, before relying on it.
- The wire format of the `ciphertext` field is defined by `crates/e2ee/src/wire.rs` and documented there. Replacing the implementation means a new envelope version.
- Because the server only sees public keys and ciphertext, this choice does not change the server's threat model.
