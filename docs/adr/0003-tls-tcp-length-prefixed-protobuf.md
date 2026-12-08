# 0003. Client transport: TLS 1.3 over TCP with length-prefixed protobuf frames

Status: accepted

## Context

The client is a terminal app. We want low overhead, no HTTP machinery, and a protocol that Erlang can parse with built-in socket options.

## Decision

Clients connect with TLS 1.3 to the gateway. Each message is a big-endian `u32` length followed by a protobuf `ClientFrame` or `ServerFrame`. The gateway terminates TLS itself (Erlang `ssl` through Ranch) with `{packet, 4}` framing. See `docs/protocol/wire-protocol.md`.

## Consequences

- Minimal overhead and a tiny parser; request ids give multiplexing.
- No free proxy or browser compatibility. A WebSocket adapter can be added later in front of the same connection process.
- TLS is transport security only. It is not the E2EE (see ADR 0002).
