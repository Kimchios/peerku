# 0008. Delivery is at-least-once through a Postgres mailbox with a 30-day TTL

Status: accepted

## Context

Messages for offline devices must be held without turning the server into a history store.

## Decision

`SubmitMessage` stores one ciphertext row per recipient device and assigns a per-conversation `server_seq` in the same transaction. Rows are deleted on ack and expire after 30 days. Submission is idempotent on `client_message_id`; clients de-duplicate redeliveries.

## Consequences

- Simple and crash safe; pushing to online devices is only an optimisation.
- Clients must be idempotent.
- No server-side history or sync: new devices cannot read old messages.
- Redis or NATS JetStream mailboxes were considered and rejected to avoid a second stateful system.
