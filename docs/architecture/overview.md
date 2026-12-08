# Architecture overview

Peerku's server is a small polyglot system. Each language is used where it is strongest:

- **Erlang/OTP** holds the long-lived client connections and routes pushes between nodes. One lightweight process per connection, supervised, clustered with the standard library.
- **Rust** implements the business logic and persistence behind gRPC. Memory safety and sqlx's typed database access suit the code that handles keys, sessions and queued ciphertext.
- **PostgreSQL** is the only stateful dependency.

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
flowchart LR
    subgraph clients [Terminal clients]
        C1[peerku CLI]
        C2[peerku CLI]
    end

    subgraph atlas [node: atlas]
        GA[gateway<br/>Erlang/OTP]
        EA[edge-agent<br/>Rust]
        GA <-- "Unix socket<br/>length-prefixed protobuf" --> EA
    end
    subgraph droplet [node: droplet]
        GD[gateway<br/>Erlang/OTP]
        ED[edge-agent<br/>Rust]
        GD <-- Unix socket --> ED
    end

    C1 -- "TLS 1.3 + protobuf frames" --> GA
    C2 -- "TLS 1.3 + protobuf frames" --> GD
    GA <-- "Erlang distribution<br/>pg registry" --> GD

    subgraph backend [Rust gRPC services, mTLS]
        ID[identity]
        KY[keys]
        CV[conversations]
        MS[messaging]
    end
    EA -- gRPC --> ID & KY & CV & MS
    ED -- gRPC --> ID & KY & CV & MS

    subgraph pg [PostgreSQL, one schema per service]
        S1[(identity)]
        S2[(keys)]
        S3[(conversations)]
        S4[(messaging)]
    end
    ID --- S1
    KY --- S2
    CV --- S3
    MS --- S4
```

## Responsibilities

| Component | Owns | Never does |
|---|---|---|
| **gateway** (Erlang) | TLS termination, framing, connection state machine, cluster-wide device registry, pushing envelopes to connected devices | Touch the database, interpret ciphertext, log or store client IPs |
| **edge-agent** (Rust) | The mTLS gRPC clients, request dispatch, retries, draining mailboxes on connect | Hold connections to end users |
| **identity** | Accounts, devices, challenge-response login, opaque sessions | Store passwords (there are none) |
| **keys** | Public prekey material: signed prekeys and one-time prekeys | See any private key |
| **conversations** | Who is in which conversation (1:1 now, groups later) | See message content |
| **messaging** | Per-device mailbox of ciphertext, server sequence numbers, 30-day TTL | Decrypt anything |
| **PostgreSQL** | Durable state, one schema and one role per service | Cross-service joins |

## Design rules

1. **The server is untrusted for content.** It stores and relays opaque ciphertext. See the [threat model](../security/threat-model.md).
2. **TLS is not the E2EE.** TLS 1.3 protects the hop between client and gateway. Message confidentiality comes from the Signal protocol (X3DH + Double Ratchet) between client devices.
3. **Durability lives in Postgres, speed lives in Erlang.** A push to a connected device is an optimisation. If it is missed, the message is already in the recipient's mailbox.
4. **Services own their data.** No cross-schema foreign keys and no shared tables. Services talk over gRPC only.
5. **One contract.** Every message shape is defined once, in [`proto/`](../../proto), and checked with `buf lint` and `buf breaking`.
6. **Groups are designed in, not built.** Conversations are n-party in the schema and protos; only the direct case is implemented.

## Repository layout

```
peerku/
|-- proto/                shared protobuf contracts (buf module)
|-- crates/
|   |-- proto/            generated Rust types for every proto package
|   |-- common/           settings, telemetry, mTLS, db pool, limits, server skeleton
|   `-- e2ee/             X3DH, the Double Ratchet, safety numbers
|-- clients/peerku/       the terminal client
|-- services/
|   |-- identity/         Rust gRPC service
|   |-- keys/             Rust gRPC service
|   |-- conversations/    Rust gRPC service
|   |-- messaging/        Rust gRPC service
|   |-- edge-agent/       Rust sidecar (Unix socket in, mTLS gRPC out)
|   `-- gateway/          Erlang/OTP release (rebar3)
|-- deploy/               production: quadlets, deploy.sh, HAProxy, backups, server setup
|-- infra/
|   |-- compose/          local stack (Postgres, 4 services, 2 gateway nodes, observability)
|   |-- docker/           Dockerfiles
|   |-- postgres/init/    schemas and per-service roles
|   |-- observability/    Prometheus, Grafana, OpenTelemetry Collector
|   `-- certs/            development CA and certificate generator
|-- config/               limits.toml, codenames.toml
|-- docs/                 you are here
`-- .github/workflows/    CI
```
