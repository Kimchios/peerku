# edge-agent

One per gateway node. Accepts length-prefixed protobuf frames from the local gateway on a Unix domain socket and turns them into mTLS gRPC calls to `identity`, `keys`, `conversations` and `messaging`.

| | |
|---|---|
| Socket | `PEERKU_EDGE_SOCKET` (default `/run/peerku/edge.sock`, mode `0660`) |
| Backends | `PEERKU_{IDENTITY,KEYS,CONVERSATIONS,MESSAGING}_URL` (default `https://<name>:<port>`), lazily connected |
| Metrics | `:9105` |
| Protocol | [docs/protocol/edge-protocol.md](../../docs/protocol/edge-protocol.md) |

Layout: `uds.rs` (socket and framing), `dispatch.rs` (frame to backend routing), `backends.rs` (gRPC clients), `ratelimit.rs` (per account token buckets, bounded, in memory).

`dispatch.rs` implements the full routing table from [edge-protocol](../../docs/protocol/edge-protocol.md): login steps, registration, message submission with membership and device checks, acks, prekeys, conversations, and the mailbox drain on connect.
