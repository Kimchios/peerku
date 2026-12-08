# 0012. Tooling: buf, just, pinned toolchains, codenamed nodes

Status: accepted

## Context

A polyglot repository needs one obvious way to lint, build, test and run.

## Decision

`buf` lints and breaks-checks the protos; `just` is the task runner; Rust is pinned in `rust-toolchain.toml` and Erlang, rebar3, buf and just in `.tool-versions`. Component names are short and unprefixed; running instances get a free-form codename (`NODE_CODENAME`) such as atlas or droplet.

## Consequences

- `just ci` runs what CI runs.
- Short crate names are fine because nothing is published to crates.io (`publish = false`).
- Codenames make logs and dashboards readable but need a pool (`config/codenames.toml`) to avoid collisions.
