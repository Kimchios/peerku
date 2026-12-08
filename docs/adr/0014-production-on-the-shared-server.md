# 0014. Production runs on the shared server as its own user, built from source there

Status: accepted

## Context

Peerku's production runs on the same server as Keroku and hypaware. Keroku already runs rootless podman quadlets under `ubuntu`, builds images in CI and pushes them to GHCR. Peerku needs the same safety (a deploy key that can run one thing, rollbacks, refusal of older commits) without being able to disturb Keroku, and its clients speak raw TLS, which Cloudflare's proxy can't carry.

## Decision

* Peerku runs as its own user, `peerku`, with rootless podman quadlets from `deploy/quadlet/`. It never touches the `ubuntu` user or Keroku's ports.
* The server builds the images itself from the commit's source, which the deploy sends as a tarball over ssh to a forced command (`deploy/deploy.sh`). There is no registry: the repo is public, the build is reproducible from the commit, and one less service holds images and tokens. Builds run at low CPU priority because Keroku shares the machine.
* HAProxy, in TCP mode, owns the public port 7443 and passes TLS through to two gateway nodes on the host loopback, checking each node's `/healthz`. A rolling deploy restarts one node at a time while HAProxy sends clients to the other.
* The host firewall caps new connections per address on 7443, like it does for ssh.
* Two CAs: one for the public gateway certificate, built into every client; one for internal mTLS.

## Consequences

* A deploy compiles on the production machine, about 4 minutes. Keroku's processes keep priority.
* No image registry to secure, prune or pay for. A rollback uses the `:previous` images kept on the server.
* Without a domain the client pins the address and the gateway CA; moving to a domain needs a new certificate and a client release.
* HAProxy holds no logs, so client addresses stay out of every log on the server.
