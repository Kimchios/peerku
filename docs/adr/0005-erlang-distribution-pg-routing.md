# 0005. Cross-node routing uses native Erlang distribution and `pg`

Status: accepted

## Context

A message for a device must reach whichever gateway node holds its connection.

## Decision

Gateway nodes form an Erlang cluster. Each authenticated connection joins a `pg` group named after its device id; the router looks up the group and sends the envelope to the process, local or remote. Delivery is best effort because the message is already durable in the mailbox.

## Consequences

- No extra infrastructure (no Redis or NATS) and sub-millisecond local routing.
- Cluster traffic is plaintext by default; run it on a private network or enable TLS distribution.
- A network partition can leave a device registered on two sides; the next delivery still lands in the mailbox, and a reconnect supersedes stale registrations.
- Swapping in NATS later only touches `gateway_registry` and `gateway_router`.
