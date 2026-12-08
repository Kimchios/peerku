# 0007. Authentication: device-key challenge-response and opaque server-side sessions

Status: accepted

## Context

Users hold device identity keys already. Passwords would add a secret for the server to protect, and recovery flows we do not want.

## Decision

Login proves possession of the device identity key by signing a single-use server nonce. On success the server issues an opaque random session token; only its SHA-256 hash is stored in Postgres. The token is usable for resuming after reconnect.

## Consequences

- Nothing password-like is stored on the server.
- Sessions are revocable at once, unlike stateless tokens (PASETO and JWT were rejected for that reason).
- Account recovery is out of scope: losing every device key means losing the account.
