# 0004. A Rust edge-agent sidecar bridges the gateway to the gRPC services

Status: accepted

## Context

The gateway must call four mTLS gRPC services. Erlang gRPC clients exist but add dependency risk (HTTP/2, connection pools, retries, mTLS) in the most latency-sensitive component.

## Decision

Run a Rust `edge-agent` next to every gateway node. They talk over a Unix domain socket with the same length-prefixed protobuf framing. The edge-agent owns the generated gRPC clients, mTLS, pooling and dispatch.

## Consequences

- The gateway needs nothing beyond `gen_tcp` and protobuf.
- One extra process per node and a local protocol to maintain (`docs/protocol/edge-protocol.md`).
- Colocation is required: same host, or same pod with a shared socket directory.
- If the edge-agent restarts, in-flight requests fail with `UNAVAILABLE` and the gateway reconnects automatically.
