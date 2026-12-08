# Data model

One PostgreSQL instance, **one schema per service, one login role per service**. A role can only use its own schema, and its `search_path` is set to it, so even sqlx's `_sqlx_migrations` table lives inside the service's schema. There are no foreign keys across schemas; references to other services' ids (`user_id`, `device_id`) are validated through gRPC.

Roles and schemas are created by [`infra/postgres/init/00-roles.sh`](../../infra/postgres/init/00-roles.sh). Migrations live next to each service in `services/<name>/migrations/` and run at service start.

## identity

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
erDiagram
    users ||--o{ devices : has
    devices ||--o{ auth_challenges : "logs in with"
    devices ||--o{ sessions : holds
    users { uuid user_id PK
            text username UK "^[a-z0-9_]{3,32}$" }
    devices { uuid device_id PK
              uuid user_id FK
              bytea identity_key
              int registration_id }
    auth_challenges { uuid challenge_id PK
                      bytea nonce
                      timestamptz expires_at
                      timestamptz consumed_at }
    sessions { uuid session_id PK
               bytea token_hash UK "SHA-256 of opaque token"
               timestamptz expires_at }
```

Session tokens are random and opaque; only their SHA-256 hash is stored, so a database leak does not yield usable tokens.

## keys

`signed_prekeys(device_id, key_id, public_key, signature, active)` with a partial unique index allowing one active signed prekey per device.
`one_time_prekeys(device_id, key_id, public_key, consumed_at)` with a partial index on unconsumed rows. Fetching takes one row with `FOR UPDATE SKIP LOCKED` and sets `consumed_at`, so two initiators never get the same key.

## conversations

`conversations(conversation_id, kind in ('direct','group'))`, `members(conversation_id, user_id, role, left_at)` and `direct_pairs(user_lo, user_hi, conversation_id)` with `CHECK (user_lo < user_hi)`, which guarantees exactly one direct conversation per pair regardless of who opens it first. Groups reuse `conversations` and `members` unchanged.

## messaging

`conversation_seq(conversation_id, last_seq)` is incremented in the same transaction that inserts mailbox rows.
`mailbox(recipient_device_id, message_id, conversation_id, server_seq, client_message_id, sender_*, envelope_type, ciphertext, sealed_sender, created_at, expires_at)`:

- primary key `(recipient_device_id, message_id)`
- drain index `(recipient_device_id, created_at, message_id)`
- idempotency: unique `(recipient_device_id, client_message_id)`
- `ciphertext` capped at 64 KiB by a `CHECK`
- `expires_at` defaults to `now() + 30 days`; the service purges expired rows hourly
- rows are deleted on ack, so the server holds no history
