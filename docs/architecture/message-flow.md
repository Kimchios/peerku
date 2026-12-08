# Message flow

Notation: `C-alex` / `C-bo` are clients, `GW-a` / `GW-b` gateway nodes (say atlas and droplet), `EA` an edge-agent, `PG` the Postgres schemas.

> Status: everything below is implemented and exercised by the `peerku` client against the local stack. Group conversations and the multi-device linking flow are the parts that remain reserved.

## 1. Register and log in

Accounts are a username plus a device keypair. There are no passwords.

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
sequenceDiagram
    participant C as client
    participant G as gateway
    participant E as edge-agent
    participant I as identity
    C->>G: TLS 1.3 handshake
    C->>G: ClientHello(username, device_id)
    G->>G: validate shape, check protocol version
    G-->>C: ServerHello(node)
    G->>E: AuthBegin
    E->>I: BeginAuth
    I-->>E: challenge_id, nonce (single use, 60 s)
    E-->>G: AuthChallengeIssued
    G-->>C: AuthChallenge
    C->>G: AuthResponse(signature over nonce)
    G->>E: AuthFinish
    E->>I: FinishAuth (verify with device identity key)
    I-->>E: user_id, opaque session token
    E-->>G: AuthOutcome(ok)
    G->>G: register device in pg (kicks older connection)
    G-->>C: AuthResult(session_token)
    G->>E: DeviceConnected
```

Registration (`RegisterAccount`) is an unauthenticated request carrying the first device's public identity key and a proof of possession. It is reachable only before a session exists and is rate limited per address by the edge.

On reconnect a client may send `ResumeSession(token, device_id)` instead of repeating the challenge.

## 2. Start a conversation

1. `FetchPrekeyBundles(user_id)` goes through the gateway and edge-agent to **keys**, which returns one bundle per active device of the peer and consumes one one-time prekey from each.
2. The client runs X3DH locally against every bundle, producing a session per peer device.
3. `OpenDirectConversation(peer_username)` asks **conversations** to get or create the single direct conversation for the pair (`direct_pairs` guarantees uniqueness).

## 3. Send a message, recipient online

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
sequenceDiagram
    participant A as alex (atlas)
    participant GA as gateway atlas
    participant EA as edge-agent atlas
    participant M as messaging
    participant PG as Postgres
    participant GD as gateway droplet
    participant B as bo (droplet)

    A->>GA: SendMessage(conversation, one ciphertext per recipient device)
    GA->>EA: ForwardRequest
    EA->>M: SubmitMessage
    M->>PG: BEGIN; bump conversation_seq; INSERT mailbox rows (one per device); COMMIT
    M-->>EA: message_id, server_seq, deliveries[]
    EA-->>GA: SendResult
    GA-->>A: SendResult (stored; not yet delivered)
    EA-->>GA: push(device_id, envelope) for each delivery
    GA->>GA: pg lookup device_id (cluster-wide)
    GA-)GD: {push, envelope} via Erlang distribution
    GD-->>B: Delivery(envelope)
    B->>GD: AckMessages(message_id)
    GD->>M: (via edge-agent) Ack
    M->>PG: DELETE mailbox row
```

Key properties:

- **Stored before pushed.** `SendResult` means the ciphertext is durable in every recipient mailbox, not that it was delivered.
- **Idempotent.** Retrying with the same `client_message_id` never creates duplicates (unique index on `(recipient_device_id, client_message_id)`).
- **Ordered.** `server_seq` is assigned in the same transaction as the inserts, so it is gap-free and strictly increasing per conversation.
- **At-least-once.** A message is redelivered until acked. Clients de-duplicate on `client_message_id`.

## 4. Recipient offline

Nothing is pushed. The rows wait in `messaging.mailbox`. When the device connects and authenticates, the gateway sends `DeviceConnected` to its edge-agent, which pages through `FetchPending` and pushes each envelope. The client acks as it processes them. Rows older than 30 days are purged hourly.

## 5. Multi-device

Each device is addressed individually: the sender produces one ciphertext per recipient device (and per own other device for sync). The server fans out nothing; it just stores one row per `(recipient_device_id, message_id)`.
