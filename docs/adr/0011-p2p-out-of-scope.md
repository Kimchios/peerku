# 0011. Direct P2P mode is out of scope for the server

Status: accepted

## Context

The README describes two modes: server-routed chat and Direct P2P, which bypasses the server and exposes IPs to the peer.

## Decision

This repository implements server-routed chat only. P2P is a client feature. No rendezvous or hole-punching signalling is built or reserved in the protos; the docs only mark the boundary.

## Consequences

- A smaller attack surface and a cleaner privacy story (the server never learns peer addresses).
- If signalling is wanted later it would be a new proto package and an opt-in service, not a change to the existing ones.
