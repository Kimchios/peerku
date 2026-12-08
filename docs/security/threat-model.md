# Threat model

Scope: the Peerku **server** in server-routed mode. Client software and Direct P2P mode are out of scope.

> TLS is not the E2EE. TLS 1.3 secures the link between a client and the gateway. Confidentiality of messages comes from Signal-protocol sessions (X3DH + Double Ratchet) between client devices. A server that terminates TLS still sees only ciphertext.

## What the server can and cannot see

| The server **can** see | The server **cannot** see |
|---|---|
| Usernames and device ids | Message content |
| Public identity, signed-prekey and one-time-prekey keys | Any private key |
| Which users share a conversation | Ratchet state or session keys |
| That a ciphertext was sent from sender device to recipient device, when, and how large (`server_seq`, timestamps, sizes) | Whether two clients also talk peer-to-peer |
| Whether a device is currently connected | Client IP addresses *as stored data* (see below) |

**IP addresses.** A client's address is visible at the TCP/TLS layer, as it must be. The gateway never reads, logs, stores or forwards it, and it is not part of any protocol message or database column. In production HAProxy in front of the gateways writes no logs, and the host firewall holds an address for one minute in a kernel set to limit new connections per address (`CONF.md`); nothing else keeps it. Hiding the client's IP from the *other user* is the purpose of this mode, and holds because the peer only ever talks to the server.

**Sender identity.** In v1 the server sees who sent each message (it needs that for rate limiting and abuse control). The envelope reserves `sealed_sender` so this can be hidden later without changing the message layout ([ADR 0009](../adr/0009-metadata-minimisation.md)).

## Adversaries

| Adversary | Can do | Mitigation |
|---|---|---|
| Passive network observer | See encrypted traffic, sizes, timing | TLS 1.3; sizes and timing remain visible (not hidden) |
| Active network attacker | Try to impersonate the server | TLS server authentication; clients pin the CA |
| Curious or compromised server operator | Read the database, memory, logs | Content is ciphertext; no private keys or passwords exist server-side; session tokens stored hashed; logs carry no IPs or content |
| Compromised server that *acts* | Substitute a user's identity or prekeys to run a man-in-the-middle | **Not prevented by the server.** The client trusts the first key it sees, warns in the conversation when a key changes, and lets two people compare a 60 digit safety number out of band (`/verify`). Key transparency is future work |
| Malicious client / spammer | Flood requests, exhaust one-time prekeys, mass-register | Per-connection in-flight cap and frame ceiling, envelope limits, at most 3 sign ups per connection, per account limits on sending, key fetches and uploads, opening and listing chats and account deletion, new connections per address capped by the host firewall (Known limitations, 7) |
| Stolen database backup | Offline analysis | Hashed tokens, ciphertext only, 30-day mailbox TTL; encrypt backups at rest |
| Stolen session token | Resume a session | Short-lived, revocable immediately (server-side sessions); a resume still needs the device id |
| Lateral movement inside the cluster | Call internal services | mTLS on every internal gRPC hop; per-service database roles with access to their own schema only |

## Trust boundaries

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
flowchart LR
    internet((Internet)) -- "TLS 1.3" --> gw[gateway]
    subgraph trusted [Trusted network: mTLS + schema isolation]
        gw -- "Unix socket" --> ea[edge-agent]
        ea -- "mTLS gRPC" --> svc[Rust services]
        svc -- "per-role" --> db[(Postgres)]
    end
```

The gateway is the only component exposed to untrusted input and is therefore deliberately thin: it validates shape and size, enforces the state machine, and forwards. Authorisation decisions happen in the Rust services using the authenticated identity attached by the gateway path, never an identity named inside client data.

## Known limitations

1. **No key transparency**; identity-key substitution by the server is detectable only by comparing safety numbers, and only from the moment people do.
2. **Metadata**: who talks to whom and when is visible to the server in v1.
3. **Traffic analysis** by message size and timing is not defended against.
4. **Denial of service**: basic caps exist; volumetric protection belongs to the network edge.
5. **Post-quantum**: X3DH is not quantum-resistant. A PQXDH-style KEM prekey can be added as new optional protobuf fields without breaking existing clients.
6. **Erlang distribution** is plaintext by default inside the cluster network. Use a private network, or `inet_tls` distribution, in production.
7. **Limits are per node and in memory.** Per account limits (`services/edge-agent/src/ratelimit.rs`) live in each edge-agent, so a client that reconnects to the other node gets a second allowance, and a restart forgets them. Registration is capped at 3 per connection and by the per address connection limit, so a determined client with many addresses can still register many names or drain one person's one-time prekeys (sessions still work, with slightly weaker forward secrecy for the first message).

## Security checklist for changes

- Does the change put plaintext, a key or a token into a log line, metric label or trace attribute? It must not.
- Does it trust an id from the client frame rather than the authenticated session?
- Does it add a cross-schema query or credential?
- Does it log or store a peer address?
