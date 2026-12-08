# proto (crate)

Generated Rust types and tonic client/server stubs for every package in [`/proto`](../../proto). Nothing is hand-written except the module nesting in `src/lib.rs`, which must mirror the protobuf package names because generated code uses relative paths between packages.

Needs `protoc` on `PATH` at build time.

```rust
use proto::identity::v1::identity_service_server::IdentityServiceServer;
use proto::common::v1::{Envelope, ErrorCode};
```
