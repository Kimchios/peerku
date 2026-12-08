# Architecture decision records

Short records of decisions that shape the server. To change one, add a new ADR that supersedes it rather than editing history.

| # | Decision |
|---|---|
| [0001](0001-polyglot-erlang-rust.md) | Polyglot architecture: Erlang gateway, Rust services, PostgreSQL |
| [0002](0002-signal-protocol-e2ee.md) | End-to-end encryption uses X3DH and the Double Ratchet |
| [0003](0003-tls-tcp-length-prefixed-protobuf.md) | Client transport: TLS 1.3 over TCP with length-prefixed protobuf frames |
| [0004](0004-edge-agent-sidecar.md) | A Rust edge-agent sidecar bridges the gateway to the gRPC services |
| [0005](0005-erlang-distribution-pg-routing.md) | Cross-node routing uses native Erlang distribution and `pg` |
| [0006](0006-schema-per-service-postgres.md) | One Postgres instance, one schema and one role per service |
| [0007](0007-challenge-response-auth-opaque-sessions.md) | Authentication: device-key challenge-response and opaque server-side sessions |
| [0008](0008-at-least-once-mailbox-30d.md) | Delivery is at-least-once through a Postgres mailbox with a 30-day TTL |
| [0009](0009-metadata-minimisation.md) | Minimise metadata; the envelope is sealed-sender ready |
| [0010](0010-mtls-internal-dev-ca.md) | Internal gRPC uses mutual TLS with a scripted development CA |
| [0011](0011-p2p-out-of-scope.md) | Direct P2P mode is out of scope for the server |
| [0012](0012-tooling-buf-just-codenames.md) | Tooling: buf, just, pinned toolchains, codenamed nodes |
| [0013](0013-client-e2ee-implementation.md) | The client implements X3DH and the Double Ratchet itself |
| [0014](0014-production-on-the-shared-server.md) | Production runs on the shared server as its own user, built from source there |
| [0015](0015-safety-numbers-and-trust-on-first-use.md) | Trust on first use, safety numbers, and loud key changes |

## Template

```
# NNNN. Title

Status: proposed | accepted | superseded by NNNN

## Context
## Decision
## Consequences
```
