# peerku
Peerku is a terminal-based, End-to-End Encrypted chatting service. It gives you two ways to talk: through a server, which hides your IP from the other person, or Direct P2P, which cuts out the server entirely but exposes your IP to the peer. Choose based on whether you trust the person you're talking to.

End-to-end encrypted chat in your terminal. Your messages are encrypted on your machine, the server only carries them, and the people you talk to never see your IP. You sign up with a username and nothing else.

Server-routed chat is built and running. Direct P2P is not built yet.

## Use it

```bash
cargo install --git https://github.com/Kimchios/peerku peerku
peerku
```

Pick a username on the first run, then `/dm <username>` to start a chat. `/verify <username>` shows the safety number to compare with the other person. Everything the client does, and what it keeps on your machine, is in [docs/client.md](docs/client.md).

You need a recent Rust toolchain and `protoc` (`brew install protobuf`, or your distribution's `protobuf-compiler` and `libprotobuf-dev`).

## How it works

```
peerku --TLS 1.3--> HAProxy --> gateway (Erlang/OTP, two nodes) --Unix socket--> edge-agent (Rust)
                                                                                     | mTLS gRPC
                                             identity, keys, conversations, messaging (Rust)
                                                                                     |
                                                       PostgreSQL, one schema per service
```

- The client does all the encryption: X3DH to start a conversation, then the Double Ratchet for every message ([ADR 0013](docs/adr/0013-client-e2ee-implementation.md); not audited).
- The server stores public keys, who is in which conversation, and ciphertext waiting for someone who is offline. It deletes each message once the recipient's device confirms it, or after 30 days.
- What the server can and can't see is spelled out in [docs/security/threat-model.md](docs/security/threat-model.md).

Read [docs/architecture/overview.md](docs/architecture/overview.md) next.

## Run your own

```bash
brew install erlang rebar3 protobuf buf just colima docker docker-compose docker-buildx
just doctor        # check the tools
just up            # Postgres, the four services and two gateway nodes on your machine
just chat alice    # first run asks for a username
just chat bob      # a second account in another terminal, then /dm alice
just ci            # every check CI runs
```

Full setup and troubleshooting: [docs/runbook/local-setup.md](docs/runbook/local-setup.md). How production runs: [CONF.md](CONF.md).

## Repository

| Path | What |
|---|---|
| [`proto/`](proto) | Every message shape: the wire protocol, the edge protocol, one package per service |
| [`clients/peerku/`](clients/peerku) | The terminal client |
| [`crates/`](crates) | `e2ee` (X3DH and the Double Ratchet), `proto` (generated types), `common` (shared plumbing) |
| [`services/`](services) | `identity`, `keys`, `conversations`, `messaging`, `edge-agent` (Rust) and `gateway` (Erlang) |
| [`deploy/`](deploy) | Production: quadlets, `deploy.sh`, HAProxy, backups, server setup |
| [`infra/`](infra) | The local stack: Compose, Containerfiles, dev certificates, observability |
| [`config/`](config) | Server limits and node names |
| [`docs/`](docs) | Architecture, protocols, threat model, decisions, guides |

The rules for working on it are in [CLAUDE.md](CLAUDE.md), [DESIGN.md](DESIGN.md) and [GIT.md](GIT.md). Security reports: [SECURITY.md](SECURITY.md). Licence: AGPL-3.0, see [LICENSE](LICENSE).
