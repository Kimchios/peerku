# common

Shared runtime plumbing for the Rust binaries. No business logic.

| Module | Purpose |
|---|---|
| `settings` | `PEERKU_*` environment configuration |
| `telemetry` | JSON logs, OpenTelemetry traces (OTLP), Prometheus `/metrics` |
| `tls` | tonic mTLS configs from certificate paths |
| `db` | Postgres pool (each service uses its own role) |
| `limits` | `config/limits.toml` parsed once; username validation |
| `server` | `serve_grpc`: health service, mTLS, graceful shutdown |
| `status` | `not_implemented` and `internal` gRPC status helpers |
