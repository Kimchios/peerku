# The `peerku` terminal client

A Rust terminal app in [`clients/peerku`](../clients/peerku). It speaks the [wire protocol](protocol/wire-protocol.md) to a gateway and does all the encryption on your machine with [`crates/e2ee`](../crates/e2ee). How it looks and reads is specified in `DESIGN.md`.

## Install and start

```bash
cargo install --git https://github.com/Kimchios/peerku peerku
peerku
```

It needs a recent Rust toolchain and `protoc`. A plain `peerku` connects to the production server: its address and the CA that signed its certificate are built into the client, so there is nothing to configure. The first run asks for a username (3 to 32 characters of a-z, 0-9 and _; it can't be changed later).

## Using it

| Key or command | Does |
|---|---|
| `/dm <user>` | open, or create, a chat with someone |
| `/verify <user>` | show your safety number with them |
| `/verified` | mark it matched, while the safety number is open |
| Tab, Shift-Tab | next or previous chat |
| PgUp, PgDn | scroll the conversation |
| Esc | clear the input, close the safety number |
| `/help` | list the commands |
| `/quit`, Ctrl-C | leave |

The top bar shows which gateway node you're on (atlas or droplet). When the connection drops the client reconnects by itself, waiting a little longer each time, up to 15 seconds.

## Safety numbers

Your safety number with someone is 60 digits made from both of your identity keys and usernames. Compare it with them in person or on a call you trust: if every digit matches, nobody is in the middle, then type `/verified`. Their name gets a check mark in the chat list.

The first time you talk to someone the client trusts the key it sees. If their key changes later (they reinstalled, or someone is in the middle), the conversation says so in a warning line, a verified contact loses the check mark and gets a `!` instead, and you should compare again before trusting new messages.

## Options

| Flag | Default | Environment |
|---|---|---|
| `--profile <name>`, `-p` | `default` | `PEERKU_PROFILE` |
| `--server host:port`, `-s` | the production server | `PEERKU_SERVER` |
| `--ca <file>` | the production CA built into the client | `PEERKU_CA` |
| `--home <dir>` | `~/.local/share/peerku` | `PEERKU_HOME` |

Each profile is its own account. Against the local stack use `just chat <profile>`, which passes `--server localhost:7443 --ca infra/certs/out/ca.crt`.

## Commands for scripts

The same client core runs without the interface, so it pipes cleanly:

```bash
peerku -p alice register alice
peerku -p alice say bob "hello"
peerku -p bob listen --seconds 5          # prints "alice: hello"
peerku -p alice whoami
peerku -p alice delete-account            # asks you to type the username
```

`scripts/e2e.sh` uses them to check a whole conversation against the local stack or production.

## What is stored where

| | On the server | On your machine |
|---|---|---|
| Username, device id, public keys | yes | yes |
| Private keys, ratchet sessions | never | `state.json` |
| Message text | never; ciphertext only, until your device confirms it, for at most 30 days | `state.json` |

`~/.local/share/peerku/<profile>/state.json` is the only copy of your history and your private keys. It is mode 0600 but not encrypted at rest. Lose it and the account is gone: there is no recovery, by design.

`delete-account` removes your account, devices, keys, queued messages and memberships from the server, then deletes the profile file. The username becomes free again; anyone who registers it later has a different key, so your old contacts see a changed safety number.

## How a message travels

1. The first message to someone fetches their keys, checks that their signed prekey really comes from their identity key, runs X3DH and starts a Double Ratchet session. That first message carries the X3DH header.
2. The client sends one ciphertext per device of the other person. The server stores it and pushes it right away if they're connected, on whichever gateway node.
3. Their client decrypts it, saves it to disk, then confirms it, and the server deletes its copy.

A message delivered twice is dropped by its id. Text from other people has control characters, terminal escape sequences and bidirectional overrides replaced before it is shown or saved.

## Known limits

- The crypto is assembled from audited primitives but is not audited itself ([ADR 0013](adr/0013-client-e2ee-implementation.md)).
- One device per account in the client; the server already supports several.
- If two people message each other for the very first time at the same moment, one of them may need to send again.
- Text only: no groups, files, read receipts or typing indicators.
