# 0010. Internal gRPC uses mutual TLS with a scripted development CA

Status: accepted

## Context

Services will eventually run on shared infrastructure. Plaintext inside the network is a poor default, and a dev setup that differs from production hides TLS bugs.

## Decision

Every gRPC hop is mTLS. `infra/certs/gen-dev-certs.sh` creates a throwaway CA and per-component certificates for the local stack; `deploy/certs/gen-prod-certs.sh` creates production's, with a separate CA for the public gateway certificate. Both stacks run the same code path. Without certificates a service warns loudly and serves plaintext (for unit-level development only).

## Consequences

- Same code path everywhere, and the CA boundary doubles as service authentication.
- Certificate rotation becomes an operational duty (`CONF.md`, Certificates and Operations).
- Per-RPC authorisation still comes from the authenticated user/device the gateway attaches.
