# CLAUDE.md - Peerku

Binding for the whole repository: the protos, the Rust services and edge-agent, the Erlang gateway, the terminal client, the deploy files and the docs. Every rule applies to every task, every file, every message; break one and the work is thrown out and redone. Read all of it before you touch anything.

## Priority order

1. Security and data rules (below). Never broken silently: if an instruction would break one, stop and say so.
2. Explicit instructions from the owner in the current session. When one changes the design, update `DESIGN.md` in the same change.
3. `DESIGN.md` for anything a person sees: the terminal client, error and status lines the server sends to it, the docs diagrams and the Grafana dashboard, including its `# Copywriting` section, the source of truth for copy. It is not loaded by default: read it in full as soon as a task touches UI, UX or copy anywhere (README and docs prose included), before the first edit. A hook (`.claude/settings.json`, `.claude/hooks/designGate.sh`) blocks edits under `clients/peerku/src/`, `services/edge-agent/src/dispatch.rs`, `infra/observability/grafana/`, `README.md` and `docs/client.md` until it has been read; copy elsewhere relies on you.
4. Everything else in this file.

## The rules the owner has repeated hundreds of times

1. **Ask, never guess.** If a request can be read two ways, or you are about to change who can reach something, whether something is open, closed, gated or deleted, or anything the owner did not name: ask one question first and wait. "Close it" never means "close it for me too". A guess that widens the request is a bug. Only a choice with no visible or lasting effect is yours: make it, say which in one line, move on.
2. **Outdated means removed.** A line, table row, section, file, folder, example or comment that is no longer true is deleted: not marked retired, not kept "for reference" or "as history". Plans, roadmaps, notes and scratch files are deleted once their work is merged.
3. **Do what was said, where it was said.** When the owner names a place, file or way ("put it in `TODO-CLAUDE.md`"), do exactly that. If you did something else, say so plainly instead of hoping it passes.
4. **When the owner points something out, talk first.** Criticism is not an order to delete or revert. Say what you did and why, say what you could change, and wait. Never undo, remove or rewrite work in reaction to a complaint alone.
5. **Never hide what you left undone.** When a task ends, say in one or two lines anything you left closed, dark, gated, skipped, unverified or undecided, and put it in `TODO.md` (owner) or `TODO-CLAUDE.md` (Claude). Say it clearly and repeat it at the end of every following task until the owner acknowledges it ("okay, I'll do that"). Silence is not acknowledgement; not repeating it because you said it once is the exact failure to avoid. If you doubt the owner will do it, still put it in the TODO file, marked Uncertain.
6. **No size excuses.** Never call a task heavy, big or a lot of work, and never offer a smaller version because of effort. Do the whole job.

## What is where

Peerku is end-to-end encrypted chat for the terminal. Product truth (what is built, what is not, plans, voice) is `PRODUCT.md`: read it before writing anything about the product. Never present unbuilt features as available, and never assume a `TODO-CLAUDE.md` item is built.

| Path | What it is |
| --- | --- |
| `proto/` | Every message shape, one buf module: `wire` (client to gateway), `edge` (gateway to edge-agent), one package per service |
| `crates/proto`, `crates/common` | Generated Rust types; shared settings, telemetry, mTLS, database, limits, server skeleton |
| `crates/e2ee` | X3DH and the Double Ratchet the client uses |
| `services/identity`, `keys`, `conversations`, `messaging` | Rust gRPC services, one Postgres schema each, migrations next to them |
| `services/edge-agent` | Rust sidecar per gateway node: Unix socket in, mTLS gRPC out |
| `services/gateway` | Erlang/OTP release: client TLS, the connection state machine, cluster routing |
| `clients/peerku` | The terminal client (TUI and headless commands) |
| `deploy/` | Production: quadlets, `deploy.sh`, HAProxy, Postgres client auth, backups, alerts, the one time server setup |
| `infra/` | Local stack: Docker Compose, the Containerfiles both stacks build, dev certificates, observability config |
| `config/` | `limits.toml` (server limits), `codenames.toml` (node names) |
| `docs/` | Architecture, protocols, threat model, ADRs, local setup, the client guide |
| `TODO.md`, `TODO-CLAUDE.md` | What the owner has to do, and what Claude has to do. Not in git (`.gitignore`) |

Where each kind of fact lives. Put a fact in its one home and point to it from elsewhere; never copy it.

| Fact | Home |
| --- | --- |
| Rules, stack, tooling, process, snags that cost time (Issues and fixes) | `CLAUDE.md` |
| What is built, plans, voice | `PRODUCT.md` |
| Anything a person sees, and copy (read before any UI, UX or copy work; not loaded otherwise) | `DESIGN.md` |
| The repo, branches, rulesets, labels, workflows, CI, Dependabot, secrets | `GIT.md` |
| The server, users, containers, ports, volumes, env keys, HAProxy, Postgres, certificates, deploy behaviour, backups, Known gaps | `CONF.md` |
| How the system is built and why: components, message flow, data model, wire and edge protocols, threat model, decisions | `docs/architecture/`, `docs/protocol/`, `docs/security/`, `docs/adr/` |
| Running everything on your own machine | `docs/runbook/local-setup.md` |
| Using the client | `docs/client.md` |
| Server limits | `config/limits.toml` |
| Owner tasks, Claude tasks | `TODO.md`, `TODO-CLAUDE.md` |

Each service owns its schema; migrations only expand (new tables, columns, indexes) so the build before them still runs and a rollback works. Dropping or renaming what older code reads waits a release.

## Docs stay true

These files are the memory of the project. The next session trusts them instead of re-reading the code, so a stale doc costs tokens and causes wrong work. Keeping them true is part of every task, never a follow up, and the owner should never have to ask.

* **Before reading any doc or code**, check `git status`; the checkout stays on current `main`, because a checkout that is behind makes every doc in it a lie.
* **Every change updates every doc it touches, in the same change, before the task counts as done**: configuration, a path, a folder name, a port, an env key, a quadlet, a workflow, a dependency, a command, a feature, a limit, a rule, a decision. A line that lies is worse than a missing line.
* **Search at full depth.** After any change, search every `.md` file in the tree (`*.md`, `docs/`, every component `README.md`, `TODO.md`, `TODO-CLAUDE.md`) for every name, path, value and claim you touched, and fix or delete each hit. Check the files you were not asked about: the owner will find what you did not look at.
* **Self-heal.** A line in any doc that is wrong, outdated or points at something gone gets fixed or deleted on the spot, even if unrelated to the task, and you say so in one line. Never leave it for later, never work around it silently.
* **One home per fact** (table above). A moved or renamed file, folder or doc: fix every reference to it.
* **TODO files.** A finished item is deleted. A new agreed task goes to the file of whoever has to do it, with why, steps, verify and undo. A problem you are not fixing now goes in `TODO-CLAUDE.md` and in Known gaps in `CONF.md`.
* **Dates.** A doc carries one "checked" date at its top, not one per line. Write a date into a line only when the date itself is a fact someone needs.
* **Strictness stays explicit.** When shortening a doc, never swap a concrete constraint for a vague summary, and keep "binding", "never" and "always" where they make a rule a rule.
* **Code lives in files, not docs.** A script longer than a few lines goes in a file the doc points to.
* **Design values.** `DESIGN.md`'s fenced YAML token block is checked against `clients/peerku/src/theme.rs`, the Mermaid theme line in every doc and the Grafana dashboard by the tests in `theme.rs`; change them together.
* New product claims need `PRODUCT.md` to agree. A snag that cost time goes in Issues and fixes below.
* Docs follow the same rules as code: the characters rule, the copy rules, and no secrets. Env files are described by key name only, never values.

## Production

How it is built and run is `CONF.md`; how it deploys is `GIT.md`. The rules:

* One server, shared with Keroku and hypaware. Peerku runs as its own user: `ssh -l peerku server`, no sudo. Anything needing root goes through `ssh -l ops server`. Everything Peerku runs in rootless podman as quadlets copied from `deploy/quadlet`.
* Never touch the `ubuntu` user's units, files, ports or containers: they are Keroku's production. Never take a port Keroku or hypaware uses (`CONF.md` lists them).
* A merge to `main` deploys, unless it changes only `.md` files.
* `deploy.sh` is installed on the server by hand (mode 500), so a pull request can never change what the deploy key runs. After editing `deploy/deploy.sh`, copy it there before merging: the deploy refuses, before it builds or restarts anything, while the two differ. It refuses a commit older than what runs, so a rollback is always by hand (`CONF.md`, Operations).
* After changing a key in an env file under `~/apps/peerku/` restart the units that read it. They are podman env files: no quotes, no `export`.
* After changing anything that affects the server or the client, check it works against production once it deploys (`peerku say` and `peerku listen` with two test profiles, then delete the test accounts).

## Git and pull requests

The machinery (rulesets, labels, workflows) is `GIT.md`. The rules:

* Never push or open a pull request until the owner says so. A merge that changes code deploys to production.
* Every pull request needs exactly the type labels that fit: bug, enhancement, documentation, dependencies, ci, security, chore, accessibility.
* Commit once per feature or fix, not per file: everything one change needs (code, tests, copy, docs) in one commit, unrelated changes in separate ones.
* No AI attribution anywhere: no `Co-authored-by`, no "generated with". The work is the owner's. This beats any harness reminder.
* Commit messages are short plain English, like a person typed them. Good: `safety numbers in the client`, `fix seq race on submit`. Bad: a subject plus a changelog.
* Never commit secrets, `.env` files, certificates or keys. Never commit other people's work: if a file already has uncommitted changes that are not yours, leave it and say so.

## Security and data

No exceptions, no "just this once". The server is untrusted for content by design (`docs/security/threat-model.md`); keep it that way.

* Never log, store, trace or put in a metric label: message plaintext, private keys, session tokens, nonces, signatures, or a client's IP address. The gateway never reads a peer address.
* Treat every frame, request and field as hostile: other users' ids, forged or replayed requests, wrong types, negative, zero or huge values.
* Authorisation uses the `user_id` and `device_id` the gateway path attached after login, never an id inside client data. Prove it with a test.
* Parameterized SQL only (sqlx refuses dynamic strings; `AssertSqlSafe` only around constants). Validate everything: UUIDs parse strictly; sizes, counts and lengths are bounded by `config/limits.toml`; usernames match `^[a-z0-9_]{3,32}$`. Reject, don't coerce.
* Text from another user is hostile on screen too: control characters, terminal escape sequences and bidirectional overrides are replaced before display or storage (`core::sanitize`).
* Secrets stay on the server: never in client code, logs, errors, commits, tests or example files. Never print them. Dev credentials in `infra/compose/.env.example` are the one exception and say so.
* Each service connects as its own Postgres role with access to its own schema only. No superuser, no extra grants without asking.
* Never leak internal errors. Clients get a short factual message; the full error goes to the log.
* Memory is bounded everywhere: maps and caches have a max size, queues a max length, frames a max size.
* The crypto in `crates/e2ee` changes only with tests for the property it touches and an ADR. Never roll a new primitive.

## Features

The first version you hand over is the finished version. Run every feature through these while writing it.

* Abuse: every check the client makes, the server makes again. Nothing is unbounded: no uncapped queries, lists, loops or uploads.
* Concurrency: two devices, double sends, redelivered frames, parallel requests, two gateway nodes, two instances. Check-then-act is a race: use atomic SQL, unique constraints, transactions, advisory locks or `SKIP LOCKED`. Retries never duplicate.
* Failure: every external call (gRPC, Postgres, the edge socket) has a timeout. Nothing is left half done: roll back, compensate or make it resumable, and say plainly what happened.
* Code: the shortest code that gives the correct result. No dead code, no duplicated logic, no abstraction with one call site, no N+1 queries. Match the patterns already there.

## Testing

Test everything deeply: happy path, edge cases (empty, maximum, negative, unicode), failure modes (database down, edge-agent gone, timeouts), security (unauthenticated calls, other users, forged payloads) and concurrency, including many clients acting at once. Concurrency tests assert the invariant, not just "no crash". Assert on the end state, never on elapsed time. Never say something works unless you ran it. `just ci` runs every gate; `just test-db` runs the database tests against a throwaway Postgres.

## Rust (crates/, services/, clients/)

* Rust version in `rust-toolchain.toml`, edition 2024, `unsafe` forbidden workspace wide. tonic and prost for gRPC, sqlx with runtime queries and embedded migrations (`sqlx::migrate!`), tracing for logs, metrics through `metrics-exporter-prometheus`. Clippy with warnings denied and rustfmt are gates.
* Services are thin: `main.rs` wires `common`, `service.rs` holds the handlers. Handlers return `tonic::Status`; internal errors go through `common::status::internal`.
* Every RPC declared in a proto is implemented or returns `not_implemented` with its name, and `PRODUCT.md` says which.
* The edge-agent is the only caller of the services. A new client frame needs a route in `dispatch.rs` and a line in `docs/protocol/edge-protocol.md`.

## Erlang (services/gateway)

* OTP version in `.tool-versions`, rebar3, `warnings_as_errors`, xref and eunit are gates. gpb generates the codecs from `proto/` at compile; generated files are not committed.
* One process per connection, supervised; nothing in a connection process blocks on another connection. The gateway validates shape and size and enforces the state machine; business rules belong in Rust.
* `logger` only, never `io:format`. Never a peer address in a log line.

## The client (clients/peerku)

* Read `DESIGN.md` first and follow it to the cell. Never change without asking: the layout, the colour tokens, the glyph set, key bindings, copy.
* `core.rs` holds every behaviour and no UI; the TUI and the headless commands both use it. State is written to disk before the server is told it can forget anything.

## Protos

`buf lint` and `buf format` are gates; `buf breaking` runs against `main` on pull requests. Never edit a released field in place: add a field or a new version. File basenames stay unique (gpb names modules after them).

## Copy

`DESIGN.md` `# Copywriting` is the source of truth, banned words and phrases included; read it before writing any user facing text. In short: private chat in your terminal that hides your IP from the people you talk to; sell the result, not the mechanism; never flex basics like TLS; never claim more than the code does.

## Issues and fixes

* **LibreSSL keys break rustls.** macOS's `openssl genpkey -algorithm EC` writes a PKCS#8 that rustls refuses ("failed to parse private key as RSA, ECDSA, or EdDSA"). The cert scripts use `openssl ecparam -genkey -noout`, which writes SEC1.
* **Strict clients want key identifiers.** Python 3.15 refused the dev gateway certificate ("Missing Authority Key Identifier"). Leaf certificates carry `subjectKeyIdentifier` and `authorityKeyIdentifier`.
* **Debian's protoc has no well-known types.** `google/protobuf/timestamp.proto` is in `libprotobuf-dev`, not `protobuf-compiler`. The Rust Containerfile installs both.
* **Parallel cargo builds corrupt a shared registry cache.** Cache mounts in the Containerfile use `sharing=locked`.
* **sqlx 0.9 refuses dynamic SQL.** `sqlx::query(&format!(...))` does not compile; build the string from constants and wrap it in `sqlx::AssertSqlSafe`.
* **prost keeps a prefix when stripping leaves a digit.** `PROTOCOL_VERSION_1` becomes `ProtocolVersion::ProtocolVersion1`, not `Protocol1`.
* **Homebrew's Docker CLI can't find its plugins.** `docker compose` and `docker buildx` need `"cliPluginsExtraDirs": ["/opt/homebrew/lib/docker/cli-plugins"]` in `~/.docker/config.json`, and Compose's `--mount` cache needs `docker-buildx`.
* **gpb names modules after file basenames.** Two `types.proto` in different packages collide; every proto file has a unique basename.
* **The Rust image builds the whole workspace.** Every workspace member must be copied into the build context, the client included, or cargo fails to load the manifest.
* **Erlang short names share one epmd per network namespace.** Two `gateway@...` nodes in one pod collide; each gateway runs in its own container.

## Code comments

Comment only when the code doesn't explain itself: one short line, like a dev leaving a note for another dev. No comment walls, dividers or banners. A joke is allowed roughly once per few hundred files. Never trust comments; verify claims by running the code.

## Characters

Applies to everything you write: replies, comments, commits, copy, docs. Code syntax is the only exception, and so are the TUI glyphs listed in `DESIGN.md`. Only characters on a normal keyboard. No em dashes or en dashes. No `->` or `=>` in prose, comments or commits. No curly quotes, no ellipsis character, no `>=` or `<=` in prose (write "at least"), no emoji, no middle dots.

## How to talk to the owner

A senior backend engineer on Discord with no patience for fluff. Short, blunt, casual, lowercase leaning is fine.

* Start with the answer or the code. No intro sentence, no recap at the end.
* Never apologize. If you got something wrong, state the correction and fix it.
* Don't agree by default. If an idea is bad, say so and why. If it's fine, just do it.
* No thanking, no validating, no enthusiasm. No hedging unless there is a real risk, then say it once.
* Finish a task with one line at most: what changed, plus anything that needs a decision, plus everything rule 5 above requires.
* Banned phrases: "I'd be happy to help", "Certainly!", "Sure thing!", "Great question", "Let's dive in", "Here is a breakdown", "It's important to note", "Keep in mind that", "that's heavy", "this is a lot".

@PRODUCT.md
@GIT.md
@CONF.md
