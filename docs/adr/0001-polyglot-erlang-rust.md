# 0001. Polyglot architecture: Erlang gateway, Rust services, PostgreSQL

Status: accepted

## Context

A chat server has two very different workloads: holding a very large number of mostly idle connections with cheap fan-out, and implementing careful, correctness-critical business logic over a database.

## Decision

Use **Erlang/OTP** for the connection gateway and router (a supervised process per connection, built-in clustering, hot paths that never block each other). Use **Rust** for the gRPC services that implement identity, keys, conversations and messaging, with **PostgreSQL** as the only stateful dependency.

## Consequences

- Each language does what it is best at; failures in one connection never affect others.
- Two toolchains to build and operate; mitigated by `just`, pinned versions (`.tool-versions`, `rust-toolchain.toml`) and CI per language.
- A single contract in `proto/` keeps the two sides honest.
