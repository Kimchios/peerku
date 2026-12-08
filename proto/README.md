# proto

The single source of truth for every message shape. A [buf](https://buf.build) module (`buf.yaml`, STANDARD lint, FILE breaking rules).

| Package | File | Used by |
|---|---|---|
| `peerku.common.v1` | `peerku/common/v1/common.proto` | everything: errors, envelope, prekey types |
| `peerku.wire.v1` | `peerku/wire/v1/wire.proto` | client to gateway protocol |
| `peerku.edge.v1` | `peerku/edge/v1/edge.proto` | gateway to edge-agent (Unix socket) |
| `peerku.identity.v1` | `peerku/identity/v1/identity.proto` | `IdentityService` |
| `peerku.keys.v1` | `peerku/keys/v1/keys.proto` | `KeysService` |
| `peerku.conversations.v1` | `peerku/conversations/v1/conversations.proto` | `ConversationsService` |
| `peerku.messaging.v1` | `peerku/messaging/v1/messaging.proto` | `MessagingService` |

```bash
just proto-lint        # buf lint
just proto-format      # buf format -w
just proto-breaking    # compare against main
```

Code generation is part of the normal builds:

- **Rust**: `crates/proto/build.rs` (tonic-prost-build).
- **Erlang**: `rebar3_gpb_plugin` in `services/gateway` writes `src/gen/*_pb.erl` (git-ignored). File basenames are unique on purpose because gpb names modules after them.

Adding a service package? Add the file under `peerku/<name>/v1/`, list it in `crates/proto/build.rs` and `crates/proto/src/lib.rs`.
