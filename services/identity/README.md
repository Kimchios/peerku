# identity

Accounts, devices, challenge-response login and opaque sessions. gRPC `peerku.identity.v1.IdentityService` on `:50051`, metrics on `:9101`.

- **Schema**: `identity` (`users`, `devices`, `auth_challenges`, `sessions`). Role: `identity_svc`.
- **Auth**: the device signs a single-use nonce with its identity key; the service verifies and issues a random session token, storing only its SHA-256 hash. See [ADR 0007](../../docs/adr/0007-challenge-response-auth-opaque-sessions.md).
- **Status**: implemented, except `AddDevice` (reserved for multi-device linking, returns `NOT_IMPLEMENTED`). Identity keys are Ed25519; registration and login both verify signatures server-side. `DeleteAccount` removes the user, its devices, sessions and challenges.
- **Tests**: `tests/db.rs` against a real Postgres (`just test-db`): login, single-use challenges, expiry, bad input, 16 concurrent sign ups of one name yielding one account and no orphan device, deletion.

```bash
PEERKU_DATABASE_URL=postgres://identity_svc:dev-identity@127.0.0.1:5432/peerku cargo run -p identity
```
