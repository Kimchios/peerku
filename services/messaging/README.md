# messaging

Per-device mailboxes of opaque ciphertext. gRPC `peerku.messaging.v1.MessagingService` on `:50054`, metrics on `:9104`.

- **Schema**: `messaging` (`conversation_seq`, `mailbox`). Role: `messaging_svc`.
- `SubmitMessage` is idempotent on `(recipient_device_id, client_message_id)`, assigns a gap-free per-conversation `server_seq` and writes one row per recipient device in one transaction.
- Rows are deleted on `Ack` and expire after 30 days; a background task purges expired rows hourly (this part is implemented).
- Delivery semantics: at-least-once. See [ADR 0008](../../docs/adr/0008-at-least-once-mailbox-30d.md).
- **Status**: implemented, plus `PurgeDevice` for account deletion.
- **Tests**: `tests/db.rs`: 50 concurrent sends getting sequence numbers 1 to 50, idempotent retries, paging that survives acks, acks limited to the owning device, bad input, expiry and purge.
