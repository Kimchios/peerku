# 0009. Minimise metadata; the envelope is sealed-sender ready

Status: accepted

## Context

Even with E2EE, who talks to whom is sensitive, and the product promise includes hiding a user's IP from their peer.

## Decision

The server never stores or forwards client IPs. It sees sender and recipient in v1 (needed for rate limiting), but the `Envelope` already carries a reserved `sealed_sender` field and the `SEALED_SENDER` type so hiding the sender can be added later without a format change.

## Consequences

- Strong IP privacy now; sealed sender later, at the price of delivery tokens and harder abuse control.
- Operators must make sure load balancers and firewalls do not keep address logs.
