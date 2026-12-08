# Wire protocol (client to gateway)

Contract: [`proto/peerku/wire/v1/wire.proto`](../../proto/peerku/wire/v1/wire.proto). This page explains how the pieces fit together.

## Transport

- **TLS 1.3 over TCP**, terminated by the gateway (`:7443`). TLS 1.2 and below are refused.
- TLS protects the hop to the server. It is **not** the end-to-end encryption: message content is encrypted by the clients with the Signal protocol and the server only sees ciphertext.
- The client validates the gateway certificate against the Peerku CA (or system roots in production).

## Framing

```
+------------------------+-----------------------------+
| length: u32 big-endian | protobuf payload (length B) |
+------------------------+-----------------------------+
```

- Client to server payload: `ClientFrame`. Server to client: `ServerFrame`.
- Maximum frame: `messages.max_frame_bytes` (72 KiB by default; the 64 KiB envelope limit plus headroom). Larger frames close the connection.
- Implemented with the Erlang socket option `{packet, 4}`; the Rust edge-agent uses the same framing on its Unix socket.
- The client chooses a `request_id` per request; the matching response echoes it. Server pushes use `request_id = 0`.
- Unknown protobuf fields are ignored, so additive changes are compatible. Incompatible changes bump `ProtocolVersion`.

## Session state machine

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
stateDiagram-v2
    [*] --> hello: TLS established
    hello --> challenged: ClientHello ok, AuthChallenge sent
    hello --> authenticated: ResumeSession ok
    challenged --> authenticated: AuthResponse verified
    hello --> [*]: 10 s timeout / invalid frame
    challenged --> [*]: failure / timeout
    authenticated --> [*]: Goodbye, idle 120 s, superseded
```

Anything unexpected for the current state yields `UNAUTHENTICATED`, a `Goodbye` and a closed connection.

## Registration

Before logging in, a new client sends `RegisterAccount{username, device_name, registration_id, identity_key, proof_of_possession}` on a fresh connection. `identity_key` is the device's 32-byte Ed25519 public key; the proof is its signature over `"peerku-register-v1" || 0x00 || username`. The server answers `RegisterResult{user_id, device_id}` (or `ALREADY_EXISTS` if the name is taken) and keeps the connection open so the client can continue with `ClientHello`.

## Authentication

Login is challenge-response with the device's identity key. There are no passwords.

1. `ClientHello{protocol_version, username, device_id}`: the server answers `ServerHello{node}`.
2. Server sends `AuthChallenge{challenge_id, nonce, expires_at}`: nonce is 32 random bytes, valid for 60 s, single use.
3. Client sends `AuthResponse{challenge_id, signature}` where the signature is over the byte string
   `"peerku-auth-v1" || 0x00 || challenge_id (UTF-8) || 0x00 || nonce`, made with the device identity key (Ed25519).
4. Server replies `AuthResult{session_token, session_expires_at, user_id}`.

The `session_token` is opaque. Present it once with `ResumeSession{session_token, device_id}` to skip the challenge after a reconnect. A device has one live connection: connecting again closes the older one with `Goodbye(ALREADY_EXISTS)`.

## Requests

| Frame | Response | Purpose |
|---|---|---|
| `RegisterAccount` | `RegisterResult` | Create an account (before login only) |
| `Ping` | `Pong` | Liveness (any frame resets the 120 s idle timer) |
| `SendMessage` | `SendResult` | Submit one ciphertext per recipient device |
| `AckMessages` | `AckResult` | Confirm receipt; the server deletes the rows |
| `UploadPrekeys` | `UploadPrekeysResult` | Replace the signed prekey, add one-time prekeys |
| `FetchPrekeyBundles` | `PrekeyBundles` | Everything needed to start X3DH with each of a user's devices |
| `OpenDirectConversation` | `DirectConversation` | Get or create the 1:1 conversation with a user |
| `ListConversations` | `Conversations` | The caller's conversations, with usernames |
| `DeleteAccount` | `AccountDeleted` | Delete the account and everything the server holds for it; `confirm_username` must be the account's own username |

Pushed by the server: `Delivery{envelope}` (`request_id = 0`).

At most 32 requests may be outstanding per connection; more get `RATE_LIMITED`. The client sends `Ping` every 30 seconds so an idle session stays open.

## Envelope

`Envelope` is what a recipient receives; `DeviceEnvelope` is what a sender submits (one per recipient device).

| Field | Notes |
|---|---|
| `type` | `PREKEY_MESSAGE` (first message, X3DH header inside), `MESSAGE` (Double Ratchet), `SEALED_SENDER` (reserved) |
| `ciphertext` | Opaque, at most 64 KiB |
| `client_message_id` | Sender-chosen UUID; recipients de-duplicate on it |
| `server_seq` | Per-conversation, strictly increasing, assigned by the server |
| `sender_user_id`, `sender_device_id` | Cleared when `type = SEALED_SENDER` |
| `sealed_sender` | Reserved; must be empty in v1 |

## Errors

Every error is an `Error{code, message}` in a `ServerFrame` (and `Goodbye{reason}` when the connection closes).

| Code | Meaning |
|---|---|
| `INVALID_ARGUMENT` | Malformed frame or field |
| `UNAUTHENTICATED` | Not logged in, bad signature, expired challenge |
| `PERMISSION_DENIED` | Not a member of the conversation, etc. |
| `NOT_FOUND`, `ALREADY_EXISTS` | As named. `ALREADY_EXISTS` in a `Goodbye` means another connection took over |
| `RATE_LIMITED` | Too many requests in flight, too many sign ups on one connection, or an account over a per minute limit (`services/edge-agent/src/ratelimit.rs`); wait and retry |
| `PAYLOAD_TOO_LARGE` | Over a size limit |
| `UNAVAILABLE` | Backend down; retry with backoff |
| `PROTOCOL_VERSION_UNSUPPORTED` | Bump your client |
| `NOT_IMPLEMENTED` | The server does not do this yet |
| `INTERNAL` | A bug. Nothing sensitive in `message` |

## Limits

From [`config/limits.toml`](../../config/limits.toml):

| Limit | Value |
|---|---|
| Username | 3 to 32 characters of `[a-z0-9_]` |
| Ciphertext per envelope | 64 KiB |
| Envelopes per `SendMessage` | 64 |
| One-time prekeys per device | 100 (refill below 20) |
| Devices per account | 10 |
| Offline retention | 30 days |
| Auth challenge lifetime | 60 s |
| Session lifetime | 720 h |
