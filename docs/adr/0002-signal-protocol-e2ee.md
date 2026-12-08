# 0002. End-to-end encryption uses X3DH and the Double Ratchet

Status: accepted

## Context

The server must never read messages, must support asynchronous first messages to offline users, and should give forward secrecy and post-compromise security.

## Decision

Clients implement the Signal protocol. The server stores per-device identity keys, signed prekeys and one-time prekeys, hands out prekey bundles, and relays ciphertext. It never holds private keys.

## Consequences

- Server work is limited to a prekey directory plus a mailbox, which fits the `keys` and `messaging` services.
- Keys and sessions are per device, so multi-device falls out naturally.
- X3DH is not post-quantum. A KEM prekey (PQXDH) can be added as new optional protobuf fields later.
- MLS was considered for groups and rejected for v1: heavier server role, younger Rust ecosystem.
