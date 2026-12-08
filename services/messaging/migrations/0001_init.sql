-- messaging schema: per-device mailboxes of opaque ciphertext.
-- Rows are deleted on ack and expire after 30 days (purged hourly by the service).

-- One counter per conversation; incremented in the same transaction that
-- inserts the mailbox rows, so server_seq is gap-free per conversation.
CREATE TABLE conversation_seq (
    conversation_id uuid PRIMARY KEY,
    last_seq        bigint NOT NULL DEFAULT 0
);

CREATE TABLE mailbox (
    message_id          uuid NOT NULL,
    recipient_device_id uuid NOT NULL,
    conversation_id     uuid NOT NULL,
    server_seq          bigint NOT NULL,
    client_message_id   uuid NOT NULL,
    sender_user_id      uuid,           -- NULL for sealed-sender envelopes (reserved)
    sender_device_id    uuid,
    envelope_type       smallint NOT NULL CHECK (envelope_type IN (1, 2, 3)),
    ciphertext          bytea NOT NULL CHECK (octet_length(ciphertext) <= 65536),
    sealed_sender       bytea,
    created_at          timestamptz NOT NULL DEFAULT now(),
    expires_at          timestamptz NOT NULL DEFAULT now() + interval '30 days',
    PRIMARY KEY (recipient_device_id, message_id)
);
-- Drain a device mailbox oldest first.
CREATE INDEX mailbox_drain_idx ON mailbox (recipient_device_id, created_at, message_id);
-- Idempotent submit: retries with the same client_message_id never duplicate.
CREATE UNIQUE INDEX mailbox_idempotency_idx ON mailbox (recipient_device_id, client_message_id);
-- TTL purge.
CREATE INDEX mailbox_expiry_idx ON mailbox (expires_at);
