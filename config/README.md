# config

- `limits.toml`: server-enforced limits (usernames, envelope sizes, mailbox TTL, prekey counts, device and session limits). Single source of truth, parsed by `common::limits`.
- `codenames.toml`: pool of server codenames for `NODE_CODENAME`.
