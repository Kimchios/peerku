# infra

| Path | Purpose |
|---|---|
| `compose/compose.yaml` | Local stack: Postgres, 4 Rust services, 2 gateway nodes with edge-agents, optional observability (profile `observability`) |
| `compose/.env.example` | Development-only passwords and settings; `just up` copies it to `.env` |
| `docker/rust.Dockerfile` | Builds every Rust service in one compile, one image per service (`--target identity`); production builds from it too |
| `docker/gateway.Dockerfile` | Builds the Erlang release; production builds from it too |
| `postgres/init/00-roles.sh` | One schema and one login role per service |
| `observability/` | Prometheus config, OpenTelemetry Collector config, Grafana provisioning and the "Peerku overview" dashboard |
| `certs/gen-dev-certs.sh` | Throwaway CA and per-component certificates (output in `certs/out/`, git-ignored), from the helpers in `scripts/certs.sh` |

Use the `just` recipes (`just up`, `just up-obs`, `just down`, `just logs`) rather than calling Compose directly. This is the local stack; production is `deploy/` and `CONF.md`.
