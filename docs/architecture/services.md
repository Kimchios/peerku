# Services

Short names, no prefix. Server *instances* additionally get a codename (see below).

| Component | Kind | gRPC / listen | Metrics | Schema |
|---|---|---|---|---|
| `gateway` | Erlang/OTP release | TLS `:7443` (clients) | `:9100` `/metrics`, `/healthz` | none |
| `edge-agent` | Rust binary | Unix socket `/run/peerku/edge.sock` | `:9105` | none |
| `identity` | Rust gRPC | `:50051` | `:9101` | `identity` |
| `keys` | Rust gRPC | `:50052` | `:9102` | `keys` |
| `conversations` | Rust gRPC | `:50053` | `:9103` | `conversations` |
| `messaging` | Rust gRPC | `:50054` | `:9104` | `messaging` |

## Configuration

All configuration is environment variables. Limits are the exception: they live in [`config/limits.toml`](../../config/limits.toml).

### Rust services (via `common::Settings`)

| Variable | Meaning | Default |
|---|---|---|
| `PEERKU_GRPC_ADDR` | gRPC bind address | `0.0.0.0:<port above>` |
| `PEERKU_METRICS_ADDR` | Prometheus `/metrics` bind address | `0.0.0.0:<metrics port>` |
| `PEERKU_DATABASE_URL` | Postgres URL using the service's own role | required for the 4 services |
| `PEERKU_TLS_CERT`, `PEERKU_TLS_KEY`, `PEERKU_TLS_CA` | mTLS material; all three or none. With none, the service logs a warning and serves plaintext (development only). | unset |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | OTLP gRPC endpoint for traces | unset (no export) |
| `PEERKU_LOG_FORMAT` | `json` or `pretty` | `json` |
| `PEERKU_LIMITS_FILE` | override for `limits.toml` | embedded copy |
| `NODE_CODENAME` | codename of the host | unset |

edge-agent additionally reads `PEERKU_EDGE_SOCKET` and `PEERKU_{IDENTITY,KEYS,CONVERSATIONS,MESSAGING}_URL`.

### Gateway (via `gateway_config`)

`NODE_CODENAME` (required for releases), `PEERKU_COOKIE`, `PEERKU_LISTEN_PORT`, `PEERKU_METRICS_PORT`, `PEERKU_TLS_CERT`, `PEERKU_TLS_KEY`, `PEERKU_EDGE_SOCKET`, `PEERKU_MAX_FRAME_BYTES`, `PEERKU_CLUSTER_PEERS`, `PEERKU_HELLO_TIMEOUT_MS`, `PEERKU_IDLE_TIMEOUT_MS`, `PEERKU_MAX_INFLIGHT`, plus the standard `OTEL_*` variables.

## Codenames

Each gateway node and its colocated edge-agent share a codename, set by one variable, `NODE_CODENAME`:

- Erlang node name: `gateway@atlas`
- Compose hostname and network alias: `atlas`
- `peerku.node` attribute on traces and the `node` label on metrics
- `ServerHello.node` field sent to clients

The pool is a free-for-all list in [`config/codenames.toml`](../../config/codenames.toml). The local stack uses `atlas` and `droplet`.

## Limits

Server limits are in `config/limits.toml`. Per account request limits are in the edge-agent (`services/edge-agent/src/ratelimit.rs`); the numbers are in `PRODUCT.md`.

## Health

- Rust services: standard `grpc.health.v1.Health` on the gRPC port; `service healthcheck` (the container health check) exits 0 when the port answers, and for the edge-agent when its socket does.
- Gateway: `GET :9100/healthz`, 200 while it can reach its edge-agent and 503 otherwise (HAProxy uses it), and `bin/gateway ping` inside the container.
- Postgres: `pg_isready`.
