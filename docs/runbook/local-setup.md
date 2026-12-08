# Local setup (macOS)

## Tools

| Tool | Version (pinned) | Install |
|---|---|---|
| Rust | 1.99.1 (`rust-toolchain.toml`) | `brew install rust` or rustup |
| Erlang/OTP | 29.1.2 (`.tool-versions`) | `brew install erlang` |
| rebar3 | 3.28.0 | `brew install rebar3` |
| protoc | any recent (Rust build only) | `brew install protobuf` |
| buf | 1.75.0 | `brew install buf` |
| just | 1.59.0 | `brew install just` |
| Docker (Colima) | any recent | `brew install colima docker docker-compose docker-buildx` |

`just doctor` reports anything missing. With `mise` or `asdf`, `.tool-versions` installs the pinned Erlang, rebar3, buf and just.

Homebrew's Docker plugins need one config entry so `docker compose` and `docker buildx` are found:

```json
{ "cliPluginsExtraDirs": ["/opt/homebrew/lib/docker/cli-plugins"] }
```

in `~/.docker/config.json`. Start the VM once with `colima start --cpu 4 --memory 6`.

## First run

```bash
just certs          # throwaway development CA and certificates
just up             # build images and start the stack
just ps
```

Services started: `postgres`, `identity`, `keys`, `conversations`, `messaging`, `edge-atlas`, `gateway-atlas`, `edge-droplet`, `gateway-droplet`.

| What | Where |
|---|---|
| Gateway atlas (TLS) | `localhost:7443` |
| Gateway droplet (TLS) | `localhost:7444` |
| Gateway metrics / health | inside the network, `atlas:9100`, `droplet:9100` |
| Postgres | `127.0.0.1:5432` (`just psql`) |

Add observability with `just up-obs`: Prometheus on `127.0.0.1:9090`, Grafana on `127.0.0.1:3000` (user `admin`, password from `.env`), dashboard **Peerku overview**.

## Day to day

```bash
just chat alice    # the client against the local stack (dev CA); `just chat bob` in a second terminal
just e2e           # two throwaway accounts message each other, then delete themselves
just build         # Rust workspace + Erlang gateway
just test          # cargo test + rebar3 eunit (the database tests skip without a database)
just test-db       # cargo test against a throwaway Postgres container, so the database tests run
just lint          # buf lint, rustfmt, clippy, xref
just ci            # everything CI does
just logs gateway-atlas
just down          # stop; `just nuke` also deletes the database volume
```

## Working on one part without Docker

- **Protos**: edit `proto/`, then `just proto-lint`. Rust and Erlang regenerate on the next build.
- **Rust services** need Postgres. Start only the database with `cd infra/compose && docker compose up -d postgres`, then:
  ```bash
  PEERKU_DATABASE_URL=postgres://identity_svc:dev-identity@127.0.0.1:5432/peerku cargo run -p identity
  ```
  Without `PEERKU_TLS_*` the service serves plaintext and says so.
- **Gateway**: `cd services/gateway && rebar3 shell` (set `NODE_CODENAME`, certificate paths and `PEERKU_EDGE_SOCKET`; without an edge-agent the gateway retries and answers `UNAVAILABLE`).

## Troubleshooting

| Symptom | Fix |
|---|---|
| `--mount option requires BuildKit` | Install `docker-buildx` and add the plugin directory above |
| `Cannot connect to the Docker daemon` | `colima start` |
| Gateway cannot reach the edge-agent | Check both containers mount the same `edge-*` volume; both run as uid 10001 |
| `PEERKU_TLS_CERT, ... must be set together` | Set all three variables or none |
