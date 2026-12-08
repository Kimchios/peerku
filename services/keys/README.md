# keys

Signal-style public prekey directory. gRPC `peerku.keys.v1.KeysService` on `:50052`, metrics on `:9102`.

- **Schema**: `keys` (`signed_prekeys`, `one_time_prekeys`). Role: `keys_svc`.
- Stores **public** keys only. `FetchPrekeyBundles` returns one bundle per active device and consumes one one-time prekey from each (`FOR UPDATE SKIP LOCKED`).
- Devices are validated against `identity` over gRPC; there are no cross-schema foreign keys.
- **Status**: implemented. The caller (edge-agent) supplies each device's identity facts from `identity`, because this service owns prekeys only.
- **Tests**: `tests/db.rs`: one key per bundle, 30 concurrent fetches handing out 10 keys exactly once, one active signed prekey, bad uploads, deletion.
