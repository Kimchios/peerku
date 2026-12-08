# Peerku documentation

How Peerku is built and why. The binding rules and the facts about production live at the repo root: `CLAUDE.md` (rules), `PRODUCT.md` (what is built), `DESIGN.md` (what people see, and copy), `GIT.md` (repo and CI), `CONF.md` (the server).

| Start here | |
|---|---|
| [Architecture overview](architecture/overview.md) | Components, responsibilities, how they fit together |
| [Message flow](architecture/message-flow.md) | Register, log in, send, receive, go offline |
| [Services](architecture/services.md) | Ports, config, ownership of each component |
| [Data model](architecture/data-model.md) | Postgres schemas per service |
| [Deployment](architecture/deployment.md) | The local stack, and where production is described |
| [Wire protocol](protocol/wire-protocol.md) | Client to gateway: framing, handshake, frames, errors, limits |
| [Edge protocol](protocol/edge-protocol.md) | Gateway to edge-agent over a Unix socket |
| [Threat model](security/threat-model.md) | What the server can and cannot see |
| [ADRs](adr/) | Why each major decision was made |
| [Local setup](runbook/local-setup.md) | Running everything on your own machine |
| [The client](client.md) | Using `peerku`, what it stores, its limits |

Reading order for a new contributor: the overview, then message flow, then the wire protocol with the `.proto` files in [`proto/`](../proto), then local setup and `just up`, then `CLAUDE.md`.
