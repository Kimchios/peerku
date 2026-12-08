# Peerku

Binding product truth: what is built, what is not, plans and voice. Never present anything here as more than it is, and update this file in the same change as the product.

## What it is
Peerku is end-to-end encrypted chat you use from your terminal. Messages are encrypted on your machine and can only be read on the other person's, so the server that carries them never sees what you wrote. In server-routed mode, the one that is built, your messages travel through Peerku's server, which keeps your IP address hidden from the people you talk to and holds messages for someone who is offline until they come back, for up to 30 days. Direct P2P mode, which cuts the server out and shows your IP to the other person, is described in the README and is not built yet. Out of scope: group calls, voice, video, bots, and any web or mobile app.

## Who it is for
People who live in a terminal: developers, sysadmins, homelab people and anyone who wants private conversations without handing a phone number or an email to a service. They read the code before they trust it, they dislike accounts that ask for personal details, and they care about what the server can and can't see far more than about stickers.

## Surfaces
- The client, `peerku`, one Rust binary: a terminal UI with a chat list, the open conversation and an input line, plus scripting commands (`register`, `say`, `listen`, `whoami`). Guide: `docs/client.md`.
- The server: two gateway nodes (atlas and droplet) behind one public address, four backend services and PostgreSQL, run as described in `CONF.md`.
- There is no website, no web client and no mobile app.

## Product truth
- Accounts are a username and nothing else: no email, no phone number, no password. The username is 3 to 32 characters of a-z, 0-9 and _, and can't be changed.
- Logging in proves you hold your device's private key: the server sends a one time challenge and checks the signature. Sessions are random tokens of which the server stores only a hash.
- One device per account in the client. The server's data model and protocol already handle several devices per account; linking a second device is not built.
- Direct messages between two people. Groups are designed into the protocol and the database and are not built.
- Messages are encrypted with X3DH and the Double Ratchet, implemented in `crates/e2ee` from audited primitives. That implementation has not been audited (`docs/adr/0013-client-e2ee-implementation.md`).
- Each device makes a new signed prekey every week and keeps the old ones for 30 days, so a first message addressed to an old one still decrypts. The client uploads 100 one-time prekeys at sign up and 80 more whenever fewer than 20 are left.
- Safety numbers: `/verify <user>` shows a 60 digit number both people can compare out of band, and marks the contact verified once they match. If someone's identity key changes, the client says so in the conversation and the contact is no longer verified.
- Offline delivery: a message for someone who is offline waits on the server, encrypted, until their device fetches it, and is deleted the moment it is acknowledged or after 30 days, whichever comes first. The server keeps no history.
- Live delivery reaches the other person on whichever gateway node they are connected to.
- Text messages up to 64 KiB of ciphertext each. No files, images, reactions, edits, deletes, read receipts or typing indicators.
- Your history and keys live only on your machine, in one file per profile (`~/.local/share/peerku/<profile>/state.json`, mode 0600, not encrypted at rest). Lose it and the account is gone; there is no recovery by design.
- Abuse limits: per connection, at most 32 requests in flight, a frame ceiling of 72 KiB and 3 sign ups; per account, a burst and a steady rate per minute for sending (30, then 120 a minute), fetching keys (10, then 30), uploading keys (5, then 10), opening and listing chats (10, then 30) and deleting the account (3); per address, 30 new connections a minute (`CONF.md`).
- What the server can see: usernames, device ids, public keys, who talks to whom and when, and message sizes. Spelled out in `docs/security/threat-model.md`.

## Plans and prices
Free. The server and client are open source under AGPL-3.0 (`LICENSE`). There are no paid plans and nothing is gated.

## Voice
Direct, calm and exact. Second person, contractions, short sentences, concrete facts first. Sell what it does for the reader (private conversations, an IP that stays hidden, nothing to sign up with), never the cryptography for its own sake. Never claim more than the code does. The full rules, the banned words and phrases, and examples are `DESIGN.md` `# Copywriting`, which is binding for every line about the product.

## Brand commitments
- Primary colour #D9482B (vermilion, the red of a hanko seal; a nod to the "ku" of haiku). Its text form and fill form, every other colour, and the terminal look are in `DESIGN.md`.
- The name is always written Peerku in prose and `peerku` for the command. There is no logo yet and no mascot.
